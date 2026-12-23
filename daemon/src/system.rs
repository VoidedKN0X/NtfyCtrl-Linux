// SPDX-License-Identifier: GPL-3.0-only
//! What the service reacts to, all event-driven (no polling):
//! - the config folder (inotify): an app's registration or your topics changed;
//! - NetworkManager: connectivity comes back or the network changes → reconnect every stream;
//! - /etc/localtime (inotify): another time zone → the daily checks move with it;
//! - logind PrepareForSleep(false): back from suspend → reconnect and catch up on checks.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use ntfyctrl_common as common;
use tokio::io::unix::AsyncFd;

use crate::core::Shared;
use crate::log;

pub fn spawn_watchers(sh: &Arc<Shared>) {
    spawn_inotify(sh);
    spawn_reloader(sh);
    spawn_network(sh);
    spawn_sleep(sh);
}

/// Reloads (debounced) when asked.
fn spawn_reloader(sh: &Arc<Shared>) {
    let sh = sh.clone();
    tokio::spawn(async move {
        loop {
            sh.reload_req.notified().await;
            // Several files are often written at once (an app saves its settings).
            tokio::time::sleep(Duration::from_millis(400)).await;
            sh.reload().await;
        }
    });
}

fn add_watch(fd: i32, dir: &std::path::Path) -> i32 {
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes()) else { return -1 };
    let mask = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_MOVED_FROM | libc::IN_DELETE | libc::IN_CREATE;
    unsafe { libc::inotify_add_watch(fd, c.as_ptr(), mask) }
}

fn spawn_inotify(sh: &Arc<Shared>) {
    let sh = sh.clone();
    tokio::spawn(async move {
        let raw = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if raw < 0 {
            log::warn("no inotify: changes are picked up on Reload() only");
            return;
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let cfg = common::config_dir();
        let apps = common::apps_dir();
        let _ = std::fs::create_dir_all(&apps);
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&cfg, std::fs::Permissions::from_mode(0o700));
        add_watch(fd.as_raw_fd(), &cfg);
        add_watch(fd.as_raw_fd(), &apps);
        add_watch(fd.as_raw_fd(), std::path::Path::new("/etc"));
        // SAFETY: the inotify descriptor is ours alone and stays open while registered.
        let Ok(afd) = (unsafe { AsyncFd::register(fd) }) else { return };
        let mut buf = [0u8; 4096];
        loop {
            let Ok(mut guard) = afd.readable().await else { return };
            let n = unsafe { libc::read(afd.get_ref().as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                guard.clear_ready();
                continue;
            }
            // Only our files matter, not temporary ones being written.
            let mut relevant = false;
            let mut off = 0usize;
            let n = n as usize;
            while off + 16 <= n {
                let len = u32::from_ne_bytes(buf[off + 12..off + 16].try_into().unwrap_or([0; 4])) as usize;
                let name = &buf[off + 16..(off + 16 + len).min(n)];
                let name = String::from_utf8_lossy(name).trim_end_matches('\0').to_string();
                if name.ends_with(".json") || name == "handover" || name == "apps.d" {
                    relevant = true;
                }
                if name == "localtime" {
                    crate::schedule::time_zone_changed(&sh);
                }
                off += 16 + len;
            }
            if relevant {
                // apps.d made after we started: watch it too.
                add_watch(afd.get_ref().as_raw_fd(), &apps);
                sh.reload_req.notify_one();
            }
        }
    });
}

/// NetworkManager's state: 70 connected (global), 60 site, 50 local; below that, offline.
fn spawn_network(sh: &Arc<Shared>) {
    let sh = sh.clone();
    tokio::spawn(async move {
        let Ok(sys) = zbus::Connection::system().await else {
            log::debug("no system bus: always online");
            return;
        };
        const NM: &str = "org.freedesktop.NetworkManager";
        const NM_PATH: &str = "/org/freedesktop/NetworkManager";
        let state = sys
            .call_method(Some(NM), NM_PATH, Some("org.freedesktop.DBus.Properties"), "Get", &(NM, "State"))
            .await
            .ok()
            .and_then(|m| m.body().deserialize::<zbus::OwnedVariant>().ok())
            .and_then(|v| u32::try_from(v).ok());
        let Some(state) = state else {
            log::debug("no NetworkManager: always online");
            return;
        };
        sh.with(|i| i.online = state >= 50);
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(NM).interface(NM).member("StateChanged").path(NM_PATH).build();
        let Ok(rule) = rule else { return };
        let Ok(mut s) = zbus::MessageStream::for_match_rule(rule, &sys, std::num::NonZeroUsize::new(16)).await else { return };
        let mut last = state;
        while let Some(Ok(m)) = s.next().await {
            let Ok(st) = m.body().deserialize::<u32>() else { continue };
            let was_online = last >= 50;
            let online = st >= 50;
            sh.with(|i| i.online = online);
            // Back online, or moved to another network (e.g. Wi-Fi → mobile): the old
            // connections are dead or will be; reconnect now rather than wait for a timeout.
            if online && (!was_online || st != last) {
                sh.kick_all("network");
            }
            last = st;
            crate::api::changed(&sh).await;
        }
    });
}

/// logind: PrepareForSleep(false) means the phone just woke up.
fn spawn_sleep(sh: &Arc<Shared>) {
    let sh = sh.clone();
    tokio::spawn(async move {
        let Ok(sys) = zbus::Connection::system().await else { return };
        const L: &str = "org.freedesktop.login1";
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(L).interface("org.freedesktop.login1.Manager").member("PrepareForSleep").build();
        let Ok(rule) = rule else { return };
        let Ok(mut s) = zbus::MessageStream::for_match_rule(rule, &sys, std::num::NonZeroUsize::new(16)).await else { return };
        while let Some(Ok(m)) = s.next().await {
            if let Ok(going) = m.body().deserialize::<bool>() {
                if going {
                    log::debug("going to sleep");
                    sh.save_now();
                } else {
                    resumed(&sh);
                }
            }
        }
    });
}

/// Back from suspend (or told so through the API, for testing).
pub fn resumed(sh: &Arc<Shared>) {
    sh.kick_all("resume");
    // Checks that fell due while asleep go now.
    sh.resched.notify_one();
}
