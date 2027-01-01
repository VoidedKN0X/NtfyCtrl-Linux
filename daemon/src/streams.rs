// SPDX-License-Identifier: GPL-3.0-only
//! The ntfy streams: one HTTP connection per server (and login), with every topic of every app on
//! it (`/<t1>,<t2>/json`). A reconnect asks for `since=` where each topic got to, and messages
//! already seen are dropped by id, so nothing is missed or shown twice after a network change or a
//! resume. Retries back off from 5 s to 5 min; a resume or the network coming back reconnects at once.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use ntfyctrl_common::{self as common, AuthRef, StreamStatus};
use serde_json::Value;

use crate::core::{Shared, anyhow_lite};
use crate::log;

/// ntfy sends a keepalive every 45 s: this long without a byte means the connection is dead.
const READ_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_LINE: usize = 256 * 1024;

pub struct Handle {
    pub topics: Vec<String>,
    pub task: tokio::task::JoinHandle<()>,
    pub status: StreamStatus,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// For the streams, and for everything that isn't a GET.
pub fn clients() -> anyhow_lite::Result<(reqwest::Client, reqwest::Client)> {
    let mut roots = rustls::RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for c in native.certs {
        let _ = roots.add(c);
    }
    if roots.is_empty() {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(#[allow(deprecated)] rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| anyhow_lite::Error(e.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok((base(cfg.clone()).build()?, changes(base(cfg)).build()?))
}

/// After 301, 302 or 303 a change goes on as a GET: its "200 OK" would only say that the page is there. After 307
/// and 308 it goes on as it is, on the same server.
fn changes(b: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    b.redirect(reqwest::redirect::Policy::custom(|a| {
        let same = a.previous().first().is_some_and(|f| f.origin() == a.url().origin());
        if same && a.previous().len() <= 5 && matches!(a.status().as_u16(), 307 | 308) { a.follow() } else { a.error("the server sent this on to another address") }
    }))
}

fn base(cfg: rustls::ClientConfig) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .use_preconfigured_tls(cfg)
        .user_agent(concat!("NtfyCtrl/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        // No address of yours goes along to a server that yours sends us on to.
        .referer(false)
        // Streams are long; pooled idle connections would only hold sockets open.
        .pool_max_idle_per_host(0)
}

fn group_key(server: &str, auth: &Option<AuthRef>) -> String {
    match auth {
        Some(a) => format!("{server}#{}", a.attributes.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&")),
        None => server.to_string(),
    }
}

/// Starts, restarts and stops streams so they match the registrations and topics.
pub fn sync(sh: &Arc<Shared>) {
    // server(+login) → topics
    let mut want: BTreeMap<String, (String, Option<AuthRef>, BTreeSet<String>)> = BTreeMap::new();
    sh.with(|i| {
        let subs = i.apps.values().flat_map(|a| a.subscriptions.iter().cloned()).chain(i.topics.iter().map(|t| t.subscription()));
        for s in subs {
            if !common::topic_ok(&s.topic) {
                continue;
            }
            let server = common::norm_server(&s.server);
            let e = want.entry(group_key(&server, &s.auth)).or_insert_with(|| (server.clone(), s.auth.clone(), BTreeSet::new()));
            e.2.insert(s.topic.clone());
        }
    });
    sh.with(|i| {
        i.streams.retain(|k, h| want.get(k).is_some_and(|(_, _, t)| t.iter().cloned().collect::<Vec<_>>() == h.topics));
    });
    for (k, (server, auth, topics)) in want {
        if sh.with(|i| i.streams.contains_key(&k)) {
            continue;
        }
        let topics: Vec<String> = topics.into_iter().collect();
        let status = StreamStatus { server: server.clone(), topics: topics.clone(), state: "connecting".into(), ..Default::default() };
        let task = tokio::spawn(run(sh.clone(), k.clone(), server.clone(), auth.clone(), topics.clone()));
        sh.with(|i| i.streams.insert(k, Handle { topics, task, status }));
    }
}

fn set_status(sh: &Arc<Shared>, key: &str, f: impl FnOnce(&mut StreamStatus)) {
    let changed = sh.with(|i| {
        let Some(h) = i.streams.get_mut(key) else { return false };
        let before = h.status.state.clone();
        f(&mut h.status);
        before != h.status.state
    });
    if changed {
        let sh = sh.clone();
        tokio::spawn(async move { crate::api::changed(&sh).await });
    }
}

fn is_local(server: &str) -> bool {
    let host = server.split_once("://").map(|x| x.1).unwrap_or(server);
    host.starts_with("127.") || host.starts_with("localhost") || host.starts_with("[::1]")
}

/// One stream, forever (until aborted by `sync`).
async fn run(sh: Arc<Shared>, key: String, server: String, auth: Option<AuthRef>, topics: Vec<String>) {
    let mut kick = sh.kick.subscribe();
    kick.borrow_and_update();
    let keys: Vec<String> = topics.iter().map(|t| format!("{server}/{t}")).collect();
    let mut backoff = 5u64;
    loop {
        // Offline: wait for the network (or a resume) rather than retrying into nothing.
        if !is_local(&server) && !sh.with(|i| i.online) {
            set_status(&sh, &key, |s| s.state = "waiting".into());
            tokio::select! {
                _ = kick.changed() => {}
                _ = tokio::time::sleep(Duration::from_secs(300)) => {}
            }
            continue;
        }
        set_status(&sh, &key, |s| s.state = "connecting".into());
        let since = sh.with(|i| keys.iter().filter_map(|k| i.progress.get(k).map(|p| p.since())).min()).unwrap_or(0);
        let mut url = format!("{server}/{}/json", topics.join(","));
        if since > 0 {
            url.push_str(&format!("?since={since}"));
        }
        let mut req = sh.http.get(&url);
        if let Some(a) = &auth {
            match crate::secrets::lookup(&sh.conn, a).await {
                Some(h) => req = req.header(reqwest::header::AUTHORIZATION, h),
                None => log::debug("no login in the keyring (yet) for a stream"),
            }
        }
        let sent = tokio::select! {
            r = req.send() => Some(r),
            _ = kick.changed() => None,
        };
        let Some(sent) = sent else { continue };
        let mut fatal = false;
        match sent {
            Ok(resp) if resp.status().is_success() => {
                backoff = 5;
                set_status(&sh, &key, |s| {
                    s.state = "connected".into();
                    s.since = since;
                    s.error.clear();
                });
                log::debug(&format!("stream {} connected ({} topics)", log::short(&server), topics.len()));
                let mut body = resp.bytes_stream();
                let mut buf: Vec<u8> = Vec::new();
                loop {
                    tokio::select! {
                        c = tokio::time::timeout(READ_TIMEOUT, body.next()) => match c {
                            Ok(Some(Ok(chunk))) => {
                                buf.extend_from_slice(&chunk);
                                while let Some(nl) = buf.iter().position(|b| *b == b'\n') {
                                    let line: Vec<u8> = buf.drain(..=nl).collect();
                                    if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                                        on_event(&sh, &key, &server, &keys, v).await;
                                    }
                                }
                                if buf.len() > MAX_LINE {
                                    buf.clear();
                                }
                            }
                            Ok(Some(Err(e))) => {
                                set_status(&sh, &key, |s| s.error = short_err(&e));
                                break;
                            }
                            Ok(None) => break,
                            Err(_) => {
                                set_status(&sh, &key, |s| s.error = "no keepalive".into());
                                break;
                            }
                        },
                        _ = kick.changed() => break,
                    }
                }
                sh.save_progress();
                set_status(&sh, &key, |s| {
                    s.state = "connecting".into();
                    s.reconnects += 1;
                });
                // A dropped stream reconnects at once (after a breath), then backs off if that fails.
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                    _ = kick.changed() => {}
                }
                continue;
            }
            Ok(resp) => {
                let code = resp.status().as_u16();
                // A wrong login or a topic you may not read: retrying fast won't help.
                fatal = matches!(code, 401 | 403 | 404);
                set_status(&sh, &key, |s| s.error = format!("HTTP {code}"));
            }
            Err(e) => set_status(&sh, &key, |s| s.error = short_err(&e)),
        }
        set_status(&sh, &key, |s| s.state = if fatal { "failed".into() } else { "waiting".into() });
        let wait = if fatal { 1800 } else { backoff };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
            _ = kick.changed() => {}
        }
        backoff = (backoff * 2).min(300);
    }
}

fn short_err(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "timeout".into()
    } else if e.is_connect() {
        "can't connect".into()
    } else if e.is_body() || e.is_decode() {
        "connection dropped".into()
    } else {
        "network error".into()
    }
}

/// Strings only, never more than `max` characters.
pub fn s(v: &Value, k: &str, max: usize) -> String {
    v.get(k).and_then(|x| x.as_str()).map(|x| x.chars().take(max).collect()).unwrap_or_default()
}

/// A text people read: one that is cut ends with "…".
pub fn text(v: &Value, k: &str, max: usize) -> String {
    let mut t = s(v, k, max + 1);
    if t.chars().count() > max {
        t.truncate(t.char_indices().nth(max - 1).map_or(0, |(i, _)| i));
        t.push('…');
    }
    t
}

async fn on_event(sh: &Arc<Shared>, key: &str, server: &str, keys: &[String], v: Value) {
    let time = v.get("time").and_then(|t| t.as_i64()).unwrap_or(0);
    match v.get("event").and_then(|e| e.as_str()) {
        Some("keepalive") => {
            sh.caught_up(keys, time);
            set_status(sh, key, |s| s.state = "connected".into());
        }
        Some("message") => {
            let topic = s(&v, "topic", 64);
            let tkey = format!("{server}/{topic}");
            if !keys.contains(&tkey) {
                return;
            }
            let id = s(&v, "id", 64);
            if !sh.accept(&tkey, &id, time) {
                log::debug("dropped a message already seen");
                return;
            }
            set_status(sh, key, |s| s.last_message = time);
            crate::own::dispatch(sh, &tkey, &topic, v).await;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_is_cut_says_so() {
        let v = serde_json::json!({"a": "é".repeat(10), "b": "é".repeat(11), "c": 5});
        assert_eq!(text(&v, "a", 10), "é".repeat(10));
        assert_eq!(text(&v, "b", 10), format!("{}…", "é".repeat(9)));
        assert_eq!((text(&v, "c", 10), text(&v, "d", 10)), (String::new(), String::new()));
    }

    #[tokio::test]
    async fn a_change_that_would_go_on_as_a_get_isnt_done() {
        use reqwest::Method;
        use std::io::{Read, Write};
        let moved = |status: u16| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let (at, seen) = (l.local_addr().unwrap(), Arc::new(std::sync::Mutex::new(vec![])));
            let log = seen.clone();
            std::thread::spawn(move || {
                for mut c in l.incoming().flatten() {
                    let mut b = [0u8; 4096];
                    let n = c.read(&mut b).unwrap_or(0);
                    let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("").replace(" HTTP/1.1", "");
                    let head = if line.ends_with("/old") { format!("{status} Moved\r\nLocation: /new") } else { "200 OK".into() };
                    log.lock().unwrap().push(line);
                    let _ = write!(c, "HTTP/1.1 {head}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            });
            (format!("http://{at}/old"), seen)
        };
        let (_, c) = clients().unwrap();
        for status in [301, 302, 303] {
            for m in [Method::DELETE, Method::POST, Method::PUT] {
                let (url, seen) = moved(status);
                assert!(c.request(m.clone(), url).send().await.unwrap_err().is_redirect());
                assert_eq!(*seen.lock().unwrap(), [format!("{m} /old")], "sent once, and nothing went on");
            }
        }
        let (url, seen) = moved(307);
        assert!(c.post(url).send().await.unwrap().status().is_success());
        assert_eq!(*seen.lock().unwrap(), ["POST /old", "POST /new"]);
    }

    #[test]
    fn one_connection_per_server_and_login() {
        let login = |user: &str| Some(AuthRef { attributes: [("server".to_string(), "https://ntfy.example.org".to_string()), ("user".to_string(), user.to_string())].into_iter().collect() });
        // Topics of one server with the same login share a stream; another login or none gets its own.
        assert_eq!(group_key("https://ntfy.example.org", &login("alice")), group_key("https://ntfy.example.org", &login("alice")));
        assert_ne!(group_key("https://ntfy.example.org", &login("alice")), group_key("https://ntfy.example.org", &login("bob")));
        assert_ne!(group_key("https://ntfy.example.org", &login("alice")), group_key("https://ntfy.example.org", &None));
        assert_eq!(group_key("https://ntfy.example.org", &None), "https://ntfy.example.org");
    }

    #[test]
    fn this_phone_is_recognised() {
        for local in ["http://127.0.0.1:8080", "http://localhost:2586", "http://[::1]:80", "127.0.0.1"] {
            assert!(is_local(local), "{local}");
        }
        for far in ["https://ntfy.example.org", "http://192.168.0.10", "https://127.example.org.evil.test".replace("127.", "x127.").as_str()] {
            assert!(!is_local(far), "{far}");
        }
    }

    #[test]
    fn fields_are_text_and_cut_to_length() {
        let v = serde_json::json!({"title": "héllo wörld", "n": 5, "nested": {"a": 1}});
        assert_eq!(s(&v, "title", 100), "héllo wörld");
        // Cut by characters, never in the middle of one.
        assert_eq!(s(&v, "title", 2), "hé");
        assert_eq!(s(&v, "n", 10), "");
        assert_eq!(s(&v, "nested", 10), "");
        assert_eq!(s(&v, "missing", 10), "");
    }
}
