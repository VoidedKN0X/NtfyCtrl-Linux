// SPDX-License-Identifier: GPL-3.0-only
//! com.vknxworks.NtfyCtrl1 on the session bus (name com.vknxworks.NtfyCtrl.Daemon, …NtfyCtrl.Test.Daemon
//! in test mode), at /com/vknxworks/NtfyCtrl:
//!
//! - Notify(app_id, tag, app_name, summary, body, actions, hints a(sv), default_action,
//!   default_target av, buttons a(sav)) → u: a Ctrl app's notification, posted as GLib would.
//! - Withdraw(app_id, tag)
//! - Reload(): read the config folder again (an app wrote its registration).
//! - CheckNow(app_id): run the app's background check now.
//! - Status() → s, History(limit) → s: JSON for the window and `ntfyctrld --status`.
//! - ClearHistory(), SendTest(topic_id, message) → b, Resumed() (behave as after a resume: reconnect,
//!   catch up), and, in test builds, com.vknxworks.NtfyCtrl1.Test.TestInvoke(id, key) (a simulated tap).
//! - signal Changed(): something the window shows changed.

use std::sync::{Arc, OnceLock, Weak};

use ntfyctrl_common::{self as common, AppStatus, Status};
use zbus::object_server::SignalEmitter;
use zbus::{OwnedVariant, interface};

use crate::core::{Shared, anyhow_lite};
use crate::notes::AppNote;

static SHARED: OnceLock<Weak<Shared>> = OnceLock::new();

fn shared() -> zbus::fdo::Result<Arc<Shared>> {
    SHARED.get().and_then(|w| w.upgrade()).ok_or_else(|| zbus::fdo::Error::Failed("starting".into()))
}

/// History, ClearHistory and SendTest are for NtfyCtrl itself: the message history and publishing
/// with a topic's stored login are not for any program on the session bus. The caller must be the
/// `ntfyctrl` window (which shows them only while unlocked) or `ntfyctrld --status`, from the same
/// folder as this service. (A program running as you can still imitate that with effort; this
/// stops the casual `busctl call`.)
async fn own_caller(sh: &Shared, hdr: &zbus::message::Header<'_>) -> zbus::fdo::Result<()> {
    let denied = || zbus::fdo::Error::AccessDenied("only NtfyCtrl itself may ask this".into());
    let sender = hdr.sender().ok_or_else(denied)?.to_owned();
    let dbus = zbus::fdo::DBusProxy::new(&sh.conn).await.map_err(|_| denied())?;
    let pid = dbus.get_connection_unix_process_id(zbus::names::BusName::Unique(sender)).await.map_err(|_| denied())?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).map_err(|_| denied())?;
    let me = std::env::current_exe().map_err(|_| denied())?;
    if same_program_folder(&exe, &me) { Ok(()) } else { Err(denied()) }
}

/// `caller` is `ntfyctrl` or `ntfyctrld` in the folder `me` runs from (a binary replaced by an
/// update shows as "… (deleted)").
fn same_program_folder(caller: &std::path::Path, me: &std::path::Path) -> bool {
    let clean = |p: &std::path::Path| std::path::PathBuf::from(p.to_string_lossy().trim_end_matches(" (deleted)"));
    let (caller, me) = (clean(caller), clean(me));
    let name = caller.file_name().and_then(|n| n.to_str()).unwrap_or("");
    matches!(name, "ntfyctrl" | "ntfyctrld") && caller.parent().is_some() && caller.parent() == me.parent()
}

pub struct Api;

#[interface(name = "com.vknxworks.NtfyCtrl1")]
impl Api {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_id: String,
        tag: String,
        app_name: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: Vec<(String, OwnedVariant)>,
        default_action: String,
        default_target: Vec<OwnedVariant>,
        buttons: Vec<(String, Vec<OwnedVariant>)>,
    ) -> zbus::fdo::Result<u32> {
        let sh = shared()?;
        if !common::app_id_ok(&app_id) || tag.len() > 512 || actions.len() > 32 || hints.len() > 32 {
            return Err(zbus::fdo::Error::InvalidArgs("not a Ctrl app's notification".into()));
        }
        let n = AppNote {
            app_id,
            tag,
            app_name,
            summary,
            body,
            actions,
            hints,
            default_action,
            default_target: default_target.into_iter().next(),
            buttons: buttons.into_iter().map(|(a, t)| (a, t.into_iter().next())).collect(),
        };
        Ok(crate::notes::post_app(&sh, n).await)
    }

    async fn withdraw(&self, app_id: String, tag: String) -> zbus::fdo::Result<()> {
        let sh = shared()?;
        crate::notes::withdraw_app(&sh, &app_id, &tag).await;
        Ok(())
    }

    async fn reload(&self) -> zbus::fdo::Result<()> {
        shared()?.reload_req.notify_one();
        Ok(())
    }

    async fn check_now(&self, app_id: String) -> zbus::fdo::Result<()> {
        let sh = shared()?;
        if !sh.with(|i| i.apps.contains_key(&app_id)) {
            return Err(zbus::fdo::Error::InvalidArgs("no such app".into()));
        }
        crate::apps::wake(&sh, &app_id, r#"{"trigger":"check"}"#.to_string());
        Ok(())
    }

    async fn status(&self) -> zbus::fdo::Result<String> {
        let sh = shared()?;
        Ok(serde_json::to_string(&status(&sh).await).unwrap_or_default())
    }

    async fn history(&self, limit: u32, #[zbus(header)] hdr: zbus::message::Header<'_>) -> zbus::fdo::Result<String> {
        let sh = shared()?;
        own_caller(&sh, &hdr).await?;
        let h: Vec<_> = sh.with(|i| i.history.iter().take(limit as usize).cloned().collect());
        Ok(serde_json::to_string(&h).unwrap_or_default())
    }

    async fn clear_history(&self, #[zbus(header)] hdr: zbus::message::Header<'_>) -> zbus::fdo::Result<()> {
        let sh = shared()?;
        own_caller(&sh, &hdr).await?;
        sh.with(|i| i.history.clear());
        changed(&sh).await;
        Ok(())
    }

    /// Publishes a test message to one of your own topics (with its login).
    async fn send_test(&self, topic_id: String, message: String, #[zbus(header)] hdr: zbus::message::Header<'_>) -> zbus::fdo::Result<bool> {
        let sh = shared()?;
        own_caller(&sh, &hdr).await?;
        let Some(t) = common::load_topics().topics.into_iter().find(|t| t.id == topic_id) else { return Ok(false) };
        let sub = t.subscription();
        let url = format!("{}/{}", sub.server, sub.topic);
        let mut r = sh.changes.post(&url).timeout(std::time::Duration::from_secs(20)).body(message);
        if let Some(a) = &sub.auth {
            if let Some(h) = crate::secrets::lookup(&sh.conn, a).await {
                r = r.header(reqwest::header::AUTHORIZATION, h);
            }
        }
        Ok(matches!(r.send().await, Ok(x) if x.status().is_success()))
    }

    async fn resumed(&self) -> zbus::fdo::Result<()> {
        crate::system::resumed(&shared()?);
        Ok(())
    }

    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Test builds only (`testhooks`), in an interface of its own so a release's D-Bus interface
/// doesn't even list it.
#[cfg(feature = "testhooks")]
pub struct TestApi;

#[cfg(feature = "testhooks")]
#[interface(name = "com.vknxworks.NtfyCtrl1.Test")]
impl TestApi {
    /// Test instance only: behave as if the notification server reported a tap on `key` of
    /// notification `id` (a real ActionInvoked can only come from the notification server).
    async fn test_invoke(&self, id: u32, key: String) -> zbus::fdo::Result<bool> {
        if !common::test_mode() {
            return Err(zbus::fdo::Error::AccessDenied("test instance only".into()));
        }
        Ok(crate::notes::invoked(&shared()?, id, key).await)
    }
}

/// Connects to the session bus and takes the name; fails when another ntfyctrld has it.
pub async fn serve() -> anyhow_lite::Result<zbus::Connection> {
    let err = |e: zbus::Error| anyhow_lite::Error(format!("{e} (is ntfyctrld already running?)"));
    let b = zbus::connection::Builder::session().name(common::bus_name()).serve_at(common::OBJECT_PATH, Api);
    #[cfg(feature = "testhooks")]
    let b = b.serve_at(common::OBJECT_PATH, TestApi);
    b.build().await.map_err(err)
}

pub async fn attach(sh: &Arc<Shared>) {
    let _ = SHARED.set(Arc::downgrade(sh));
}

/// Tells the window that something changed (at most a few times a second is plenty).
pub async fn changed(sh: &Arc<Shared>) {
    if let Ok(e) = SignalEmitter::new(&sh.conn, common::OBJECT_PATH) {
        let _ = Api::changed(&e).await;
    }
}

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse().ok())).unwrap_or(0)
}

pub async fn status(sh: &Arc<Shared>) -> Status {
    let (apps, streams, topics, handover, online) = sh.with(|i| {
        let apps: Vec<AppStatus> = i
            .apps
            .values()
            .map(|a| {
                let r = i.app_rt.get(&a.app_id).cloned().unwrap_or_default();
                AppStatus {
                    app_id: a.app_id.clone(),
                    name: a.name.clone(),
                    enabled: a.enabled,
                    resident: a.resident,
                    running: false,
                    topics: a.subscriptions.len(),
                    check_every_min: a.check_every_min,
                    next_check: r.next.values().map(|s| s.at).filter(|t| *t > 0).min().unwrap_or(0),
                    last_wake: r.last_wake,
                    wakes: r.wakes,
                    notifications: r.notifications,
                }
            })
            .collect();
        let streams = i.streams.values().map(|h| h.status.clone()).collect();
        (apps, streams, i.topics.len(), i.handover, i.online)
    });
    let mut apps = apps;
    for a in apps.iter_mut() {
        a.running = crate::apps::running(sh, &a.app_id).await;
    }
    Status {
        version: crate::VERSION.into(),
        pid: std::process::id(),
        started: sh.started,
        handover,
        online,
        streams,
        apps,
        topics,
        rss_kb: rss_kb(),
        on_screen: crate::notes::on_screen(),
    }
}

/// `ntfyctrld --status`: asks the running service; 0 when it answered, 3 when it isn't running.
pub async fn print_status() -> i32 {
    let Ok(conn) = zbus::Connection::session().await else {
        eprintln!("no session bus");
        return 3;
    };
    match conn.call_method(Some(common::bus_name()), common::OBJECT_PATH, Some(common::INTERFACE), "Status", &()).await {
        Ok(m) => {
            let s: String = m.body().deserialize().unwrap_or_default();
            let v: serde_json::Value = serde_json::from_str(&s).unwrap_or_default();
            use std::io::Write;
            let _ = writeln!(std::io::stdout(), "{}", serde_json::to_string_pretty(&v).unwrap_or(s));
            0
        }
        Err(_) => {
            use std::io::Write;
            let _ = writeln!(std::io::stdout(), "{{\"running\": false}}");
            3
        }
    }
}

#[cfg(test)]
mod tests {
    use super::same_program_folder;
    use std::path::Path;

    #[test]
    fn only_ntfyctrl_from_the_same_folder() {
        let me = Path::new("/usr/bin/ntfyctrld");
        assert!(same_program_folder(Path::new("/usr/bin/ntfyctrl"), me));
        assert!(same_program_folder(Path::new("/usr/bin/ntfyctrl (deleted)"), me));
        assert!(same_program_folder(Path::new("/usr/bin/ntfyctrld"), Path::new("/usr/bin/ntfyctrld (deleted)")));
        assert!(!same_program_folder(Path::new("/usr/bin/busctl"), me));
        assert!(!same_program_folder(Path::new("/tmp/x/ntfyctrl"), me));
        assert!(!same_program_folder(Path::new("/usr/bin/python3.12"), me));
    }
}
