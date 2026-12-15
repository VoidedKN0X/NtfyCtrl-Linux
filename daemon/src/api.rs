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

    async fn history(&self, limit: u32) -> zbus::fdo::Result<String> {
        let sh = shared()?;
        let h: Vec<_> = sh.with(|i| i.history.iter().take(limit as usize).cloned().collect());
        Ok(serde_json::to_string(&h).unwrap_or_default())
    }

    async fn clear_history(&self) -> zbus::fdo::Result<()> {
        let sh = shared()?;
        sh.with(|i| i.history.clear());
        changed(&sh).await;
        Ok(())
    }

    /// Publishes a test message to one of your own topics (with its login).
    async fn send_test(&self, topic_id: String, message: String) -> zbus::fdo::Result<bool> {
        let sh = shared()?;
        let Some(t) = common::load_topics().topics.into_iter().find(|t| t.id == topic_id) else { return Ok(false) };
        let sub = t.subscription();
        let url = format!("{}/{}", sub.server, sub.topic);
        let mut r = sh.http.post(&url).timeout(std::time::Duration::from_secs(20)).body(message);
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
