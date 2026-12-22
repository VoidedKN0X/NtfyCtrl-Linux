// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl apps' side: waking an app for a push or a background check, starting it when it isn't
//! running, and the one timer for every app's checks.
//!
//! An app is woken through its own GApplication on the session bus: the action "ntfyctrl" with a
//! JSON string ({"trigger":"push","message":{…}} or {"trigger":"check"}), so the app's own code
//! decides what to notify, exactly as when it listened itself. When the app isn't running it is
//! started with --gapplication-service (no window), which ends by itself once the check is done.
//!
//! Checks are coalesced: every app's interval is aligned to the clock (15 min checks at :00, :15, …),
//! so the phone wakes once for all of them; app starts are taken two at a time.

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
    tokio::spawn(async move {
        let target = OwnedVariant::from(zbus::Str::from(payload));
        let ok = activate_action(&sh, &app_id, "ntfyctrl", Some(target)).await;
        sh.with(|i| {
            if let Some(r) = i.app_rt.get_mut(&app_id) {
                r.wakes += 1;
                r.last_wake = common::now();
            }
        });
        if !ok {
            log::warn(&format!("couldn't wake {app_id}"));
        }
        crate::api::changed(&sh).await;
    });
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

// ---------------------------------------------------------------- the one timer

/// The next aligned time after `now` for an interval of `min` minutes.
pub fn next_aligned(now: i64, min: u32) -> i64 {
    let step = (min.max(1) as i64) * 60;
    (now / step + 1) * step
}

/// One check NtfyCtrl runs for an app.
struct Plan {
    app: String,
    kind: String,
    every_min: u32,
    first_after_s: u32,
    daily_at_min: Option<u32>,
}

impl Plan {
    fn sig(&self) -> String {
        format!("{}/{:?}", self.every_min, self.daily_at_min)
    }

    /// The next time after `now` (seconds).
    fn next_after(&self, now: i64) -> i64 {
        match (self.every_min, self.daily_at_min) {
            (0, Some(at)) => next_daily(now, at),
            (every, _) => next_aligned(now, every),
        }
    }
}

fn plans(i: &crate::core::Inner) -> Vec<Plan> {
    let mut out = vec![];
    for a in i.apps.values() {
        if a.check_every_min > 0 {
            out.push(Plan { app: a.app_id.clone(), kind: String::new(), every_min: a.check_every_min, first_after_s: a.first_check_after_s, daily_at_min: None });
        }
        for x in &a.extra_checks {
            if !x.kind.is_empty() && (x.every_min > 0 || x.daily_at_min.is_some_and(|m| m < 1440)) {
                out.push(Plan { app: a.app_id.clone(), kind: x.kind.clone(), every_min: x.every_min, first_after_s: x.first_check_after_s, daily_at_min: x.daily_at_min });
            }
        }
    }
    out
}

/// The next time the local clock shows `at_min` minutes after midnight.
pub fn next_daily(now: i64, at_min: u32) -> i64 {
    // SAFETY: localtime_r/mktime with valid pointers to locals.
    unsafe {
        // musl's time_t is 64-bit on the phone already (libc marks the alias deprecated for that change).
        #[allow(deprecated)]
        let t: libc::time_t = now as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return now + 86_400;
        }
        tm.tm_hour = (at_min / 60) as i32;
        tm.tm_min = (at_min % 60) as i32;
        tm.tm_sec = 0;
        tm.tm_isdst = -1;
        let mut at = libc::mktime(&mut tm) as i64;
        if at <= now {
            tm.tm_mday += 1;
            tm.tm_isdst = -1;
            at = libc::mktime(&mut tm) as i64;
        }
        // mktime failed: a day from now rather than a time in the past.
        if at <= now { now + 86_400 } else { at }
    }
}

pub fn spawn_scheduler(sh: &Arc<Shared>) {
    let sh = sh.clone();
    tokio::spawn(async move {
        let boot = common::now();
        loop {
            let now = common::now();
            // Plan what has no time yet, or whose interval changed; forget checks no longer asked for.
            sh.with(|i| {
                let plans = plans(i);
                for (id, r) in i.app_rt.iter_mut() {
                    r.next.retain(|kind, _| plans.iter().any(|p| &p.app == id && &p.kind == kind));
                }
                for p in plans {
                    let Some(r) = i.app_rt.get_mut(&p.app) else { continue };
                    let sig = p.sig();
                    if r.next.get(&p.kind).is_some_and(|s| s.plan == sig) {
                        continue;
                    }
                    let first_done = r.next.get(&p.kind).is_some_and(|s| s.first_done);
                    let last = r.next.get(&p.kind).map(|s| s.last).unwrap_or(0);
                    // The first check after login, then on the clock.
                    let at = if !first_done && p.first_after_s > 0 && now - boot < 600 { (boot + p.first_after_s as i64).max(now) } else { p.next_after(now) };
                    r.next.insert(p.kind.clone(), crate::core::Slot { at, plan: sig, first_done, last });
                }
            });
            let next = sh.with(|i| i.app_rt.values().flat_map(|r| r.next.values().map(|s| s.at)).min());
            // Never less than a second: whatever goes wrong in the plan, no busy loop.
            let sleep = match next {
                Some(t) => Duration::from_secs((t - now).max(1) as u64),
                None => Duration::from_secs(24 * 3600),
            };
            tokio::select! {
                _ = tokio::time::sleep(sleep) => {}
                _ = sh.resched.notified() => continue,
            }
            // Everything due within the next minute goes now, in one wake-up.
            let now = common::now();
            let due: Vec<(String, String)> = sh.with(|i| {
                let plans = plans(i);
                let mut due = vec![];
                for p in plans {
                    let Some(r) = i.app_rt.get_mut(&p.app) else { continue };
                    let Some(slot) = r.next.get_mut(&p.kind) else { continue };
                    if slot.at <= now + 60 {
                        slot.at = p.next_after(now + 60);
                        slot.first_done = true;
                        // However the plan turned out, a check runs at most every 30 seconds.
                        if now - slot.last >= 30 {
                            slot.last = now;
                            due.push((p.app, p.kind));
                        }
                    }
                }
                due
            });
            for (id, kind) in due {
                log::debug(&format!("background check for {id} {kind}"));
                let payload = if kind.is_empty() { serde_json::json!({ "trigger": "check" }) } else { serde_json::json!({ "trigger": "check", "kind": kind }) };
                wake(&sh, &id, payload.to_string());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned() {
        assert_eq!(next_aligned(0, 15), 900);
        assert_eq!(next_aligned(899, 15), 900);
        assert_eq!(next_aligned(900, 15), 1800);
        assert_eq!(next_aligned(3599, 60), 3600);
        assert_eq!(object_path("com.vknxworks.ArrCtrl.Test"), "/com/vknxworks/ArrCtrl/Test");
        let now = 1_797_000_000;
        let d = next_daily(now, 9 * 60);
        assert!(d > now && d - now <= 86_400 + 3600);
    }

    #[test]
    fn a_plan_picks_its_next_time() {
        let now = 1_797_000_000;
        let every = Plan { app: "a".into(), kind: String::new(), every_min: 30, first_after_s: 0, daily_at_min: None };
        assert_eq!(every.next_after(now), next_aligned(now, 30));
        assert!(every.next_after(now) > now && every.next_after(now) - now <= 1800);
        // A daily check: at that minute of the day, today or tomorrow, and always in the future.
        let daily = Plan { app: "a".into(), kind: "digest".into(), every_min: 0, daily_at_min: Some(7 * 60 + 30), first_after_s: 0 };
        let d = daily.next_after(now);
        assert!(d > now && d - now <= 86_400 + 3600);
        assert_eq!(daily.next_after(d - 1), d);
        assert!(daily.next_after(d) > d);
        // A changed interval is another plan (the check is planned again).
        assert_ne!(every.sig(), Plan { every_min: 15, ..Plan { app: "a".into(), kind: String::new(), every_min: 30, first_after_s: 0, daily_at_min: None } }.sig());
        assert_ne!(every.sig(), daily.sig());
    }

    #[test]
    fn only_apps_that_ask_get_checks() {
        let mut i = crate::core::Inner::default();
        i.apps.insert("com.example.Quiet".into(), AppReg { app_id: "com.example.Quiet".into(), ..Default::default() });
        i.apps.insert("com.example.Busy".into(), AppReg { app_id: "com.example.Busy".into(), check_every_min: 15, ..Default::default() });
        let p = plans(&i);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].app.as_str(), p[0].every_min), ("com.example.Busy", 15));
    }
}
