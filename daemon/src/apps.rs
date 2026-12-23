// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl apps' side: waking an app for a push or a background check (schedule.rs says when), and
//! starting it when it isn't running.
//!
//! An app is woken through its own GApplication on the session bus: the action "ntfyctrl" with a
//! JSON string ({"trigger":"push","message":{…}} or {"trigger":"check"}), so the app's own code
//! decides what to notify, exactly as when it listened itself. When the app isn't running it is
//! started with --gapplication-service (no window), which ends by itself once the check is done.
//!
//! App starts are taken two at a time.

use std::sync::Arc;
use std::time::Duration;

use ntfyctrl_common::{self as common, AppReg};
use zbus::OwnedVariant;

use crate::core::Shared;
use crate::log;

const APP_IFACE: &str = "org.freedesktop.Application";
/// How long a started app may take to appear on the bus.
const START_TIMEOUT: Duration = Duration::from_secs(25);

static STARTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

fn object_path(app_id: &str) -> String {
    format!("/{}", app_id.replace('.', "/").replace('-', "_"))
}

pub fn reap(child: std::process::Child) {
    // A thread per child would be heavy: wait for it on the blocking pool instead, so no zombie stays.
    let mut child = child;
    tokio::task::spawn_blocking(move || {
        let _ = child.wait();
    });
}

async fn has_owner(sh: &Shared, name: &str) -> bool {
    sh.conn
        .call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "NameHasOwner", &(name,))
        .await
        .ok()
        .and_then(|m| m.body().deserialize::<bool>().ok())
        .unwrap_or(false)
}

pub async fn running(sh: &Shared, app_id: &str) -> bool {
    has_owner(sh, app_id).await
}

/// The environment an app is started with: ours (the session's), its own extras, and a Wayland
/// display if the service was started without one.
fn command(reg: &AppReg, args: &[&str]) -> Option<std::process::Command> {
    let exe = std::path::Path::new(&reg.exec);
    if !exe.is_absolute() || !exe.is_file() {
        log::warn(&format!("{}: its program isn't there", reg.name));
        return None;
    }
    let mut c = std::process::Command::new(exe);
    c.args(args).envs(&reg.env).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        c.env("WAYLAND_DISPLAY", "wayland-0");
    }
    // Ours to notice a new time zone with (schedule.rs), not the app's.
    if std::env::var("TZ").is_ok_and(|z| z.ends_with("/etc/localtime")) {
        c.env_remove("TZ");
    }
    use std::os::unix::process::CommandExt;
    c.process_group(0);
    Some(c)
}

/// Makes sure the app is on the bus, starting it without a window if needed.
async fn ensure_running(sh: &Arc<Shared>, app_id: &str) -> bool {
    if has_owner(sh, app_id).await {
        return true;
    }
    let Some(reg) = sh.with(|i| i.apps.get(app_id).cloned()) else { return false };
    let _permit = STARTS.acquire().await;
    if has_owner(sh, app_id).await {
        return true;
    }
    let Some(mut cmd) = command(&reg, &["--gapplication-service"]) else { return false };
    match cmd.spawn() {
        Ok(child) => reap(child),
        Err(e) => {
            log::warn(&format!("{}: couldn't start it: {e}", reg.name));
            return false;
        }
    }
    let deadline = tokio::time::Instant::now() + START_TIMEOUT;
    let mut pause = 50u64;
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(pause)).await;
        if has_owner(sh, app_id).await {
            return true;
        }
        pause = (pause * 2).min(500);
    }
    log::warn(&format!("{}: started, but it didn't come up", reg.name));
    false
}

async fn call_app(sh: &Shared, app_id: &str, method: &str, action: Option<(&str, Option<OwnedVariant>)>) -> bool {
    let platform: std::collections::HashMap<String, OwnedVariant> = Default::default();
    let path = object_path(app_id);
    let r = match action {
        Some((name, target)) => {
            let params: Vec<OwnedVariant> = target.into_iter().collect();
            sh.conn.call_method(Some(app_id), path.as_str(), Some(APP_IFACE), method, &(name, params, platform)).await
        }
        None => sh.conn.call_method(Some(app_id), path.as_str(), Some(APP_IFACE), method, &(platform,)).await,
    };
    match r {
        Ok(_) => true,
        Err(e) => {
            log::debug(&format!("{method} on an app failed: {e}"));
            false
        }
    }
}

/// Activates the app's action (a tapped notification or button), starting the app if needed.
pub async fn activate_action(sh: &Arc<Shared>, app_id: &str, action: &str, target: Option<OwnedVariant>) -> bool {
    let lock = sh.with(|i| i.app_rt.get(app_id).map(|r| r.lock.clone()));
    let _g = match &lock {
        Some(l) => Some(l.lock().await),
        None => None,
    };
    for _ in 0..2 {
        if !ensure_running(sh, app_id).await {
            return false;
        }
        let t = target.as_ref().and_then(|t| t.try_clone().ok());
        if call_app(sh, app_id, "ActivateAction", Some((action, t))).await {
            return true;
        }
        // It may have been on its way out: once more, starting it again.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    false
}

/// A tap on a notification without a default action: the app's window, as g_application_activate.
pub async fn activate(sh: &Arc<Shared>, app_id: &str) -> bool {
    ensure_running(sh, app_id).await && call_app(sh, app_id, "Activate", None).await
}

/// Hands the app a push or a check (in the background; one at a time per app, in order).
pub fn wake(sh: &Arc<Shared>, app_id: &str, payload: String) {
    let sh = sh.clone();
    let app_id = app_id.to_string();
    tokio::spawn(async move { wake_and_wait(&sh, &app_id, payload).await });
}

/// The same; tells whether the app took it.
pub async fn wake_and_wait(sh: &Arc<Shared>, app_id: &str, payload: String) -> bool {
    let target = OwnedVariant::from(zbus::Str::from(payload));
    let ok = activate_action(sh, app_id, "ntfyctrl", Some(target)).await;
    sh.with(|i| {
        if let Some(r) = i.app_rt.get_mut(app_id) {
            r.wakes += 1;
            r.last_wake = common::now();
        }
    });
    if !ok {
        log::warn(&format!("couldn't wake {app_id}"));
    }
    crate::api::changed(sh).await;
    ok
}

/// Starts the apps that still run in the background themselves, once per session.
pub async fn start_residents(sh: &Arc<Shared>) {
    let list: Vec<AppReg> = sh.with(|i| i.apps.values().filter(|a| a.resident && !i.app_rt.get(&a.app_id).is_some_and(|r| r.resident_started)).cloned().collect());
    for reg in list {
        sh.with(|i| {
            if let Some(r) = i.app_rt.get_mut(&reg.app_id) {
                r.resident_started = true;
            }
        });
        if running(sh, &reg.app_id).await {
            continue;
        }
        let args: Vec<&str> = reg.background_args.iter().map(String::as_str).collect();
        if let Some(mut c) = command(&reg, &args) {
            match c.spawn() {
                Ok(ch) => {
                    log::info(&format!("started {} in the background", reg.name));
                    reap(ch);
                }
                Err(e) => log::warn(&format!("{}: couldn't start it: {e}", reg.name)),
            }
        }
    }
}

/// Opens NtfyCtrl's own window (at a topic's history).
pub fn open_window(topic: &str) {
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ntfyctrl"))).filter(|p| p.is_file()).unwrap_or_else(|| "ntfyctrl".into());
    let mut c = std::process::Command::new(exe);
    c.arg("--topic").arg(topic).stdin(std::process::Stdio::null());
    if let Ok(ch) = c.spawn() {
        reap(ch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_paths() {
        assert_eq!(object_path("com.vknxworks.ArrCtrl.Test"), "/com/vknxworks/ArrCtrl/Test");
    }
}
