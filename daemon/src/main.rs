// SPDX-License-Identifier: GPL-3.0-only
//! ntfyctrld: NtfyCtrl's headless service. It holds every ntfy subscription of the Ctrl apps (and
//! the extra topics you add in NtfyCtrl) on one HTTP stream per server, runs the apps' background
//! checks on one coalesced timer, and wakes an app's own code only when there is something to do,
//! so no Ctrl app has to stay in memory for its notifications.
//!
//!   ntfyctrld            run the service (systemd --user: ntfyctrl.service)
//!   ntfyctrld --status   what the running service is doing, as JSON
//!
//! No GTK here: a Tokio current-thread runtime, rustls, and zbus for D-Bus.

mod api;
mod apps;
mod core;
mod log;
mod notes;
mod own;
mod schedule;
mod secrets;
mod streams;
mod system;

use std::sync::Arc;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("ntfyctrld {VERSION}");
        return;
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    if args.iter().any(|a| a == "--status") {
        std::process::exit(rt.block_on(api::print_status()));
    }
    if let Some(a) = args.iter().find(|a| a.starts_with('-')) {
        eprintln!("ntfyctrld: unknown option {a}\nusage: ntfyctrld [--status | --version]");
        std::process::exit(2);
    }
    // Only one ntfyctrld per user (per bus name): a second one exits quietly.
    let code = rt.block_on(async {
        let sh = match core::Shared::start().await {
            Ok(sh) => sh,
            Err(e) => {
                log::warn(&format!("can't start: {e}"));
                return 1;
            }
        };
        run(sh).await
    });
    std::process::exit(code);
}

async fn run(sh: Arc<core::Shared>) -> i32 {
    system::spawn_watchers(&sh);
    notes::spawn_listener(&sh);
    sh.reload().await;
    schedule::spawn(&sh);
    apps::start_residents(&sh).await;
    log::info(&format!("ntfyctrld {VERSION} running as {}", ntfyctrl_common::bus_name()));
    // SIGTERM (systemctl stop, logout) ends the service; the on-screen notes are kept for the next start.
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
    let mut int = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).expect("signal");
    let code = tokio::select! {
        _ = term.recv() => 0,
        _ = int.recv() => 0,
        // A connection to the bus never comes back by itself, and without it nothing can be shown: systemd starts
        // the service anew.
        _ = sh.conn.closed() => {
            log::warn("the session bus ended");
            1
        }
    };
    sh.save_now();
    log::info("stopping");
    code
}
