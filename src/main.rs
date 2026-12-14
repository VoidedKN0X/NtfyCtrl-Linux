// SPDX-License-Identifier: GPL-3.0-only
//! NtfyCtrl for Linux phones: one small service for every ntfy notification of the Ctrl apps, and
//! this window to see what it does, read the history and add topics of your own (GTK4/libadwaita).
//!
//!   ntfyctrl                    the window
//!   ntfyctrl --status           what the service is doing (JSON), without opening the window
//!   ntfyctrl --handover on|off  hand the Ctrl apps' background notifications to NtfyCtrl, or back
//!   ntfyctrl --topic ID         the window at that topic's messages (a tapped notification)
//!   ntfyctrl --tab NAME         the window at a tab: overview, topics or history


/// Test and measuring hooks (environment variables) exist only in builds with the `testhooks`
/// feature; in a normal build they read as unset and their names aren't in the program.
#[cfg(feature = "testhooks")]
macro_rules! hook {
    ($n:expr) => {
        std::env::var($n)
    };
}
#[cfg(not(feature = "testhooks"))]
macro_rules! hook {
    ($n:expr) => {{
        let _ = &$n;
        Err::<String, std::env::VarError>(std::env::VarError::NotPresent)
    }};
}
#[cfg(feature = "testhooks")]
#[allow(unused_macros)]
macro_rules! hook_os {
    ($n:expr) => {
        std::env::var_os($n)
    };
}
#[cfg(not(feature = "testhooks"))]
#[allow(unused_macros)]
macro_rules! hook_os {
    ($n:expr) => {{
        let _ = &$n;
        None::<std::ffi::OsString>
    }};
}

mod app;
mod daemon;
mod data;
mod events;
mod i18n;
mod rt;
mod theme;
mod ui;

// blurbar.rs logs with tracing::info!/warn!. This app has no tracing crate: `tracing` is the app
// itself; warnings go to stderr, info is dropped.
extern crate self as tracing;
#[macro_export]
macro_rules! info { ($($t:tt)*) => { { let _ = format_args!($($t)*); } } }
#[macro_export]
macro_rules! warn { ($($t:tt)*) => { eprintln!($($t)*) } }


use adw::prelude::*;
use gtk::{gio, glib};

pub fn test_mode() -> bool {
    ntfyctrl_common::test_mode()
}

/// The app id (and the keyring items' "application"); test runs (NTFYCTRL_TEST=1) have their own.
pub fn app_id() -> &'static str {
    ntfyctrl_common::app_id()
}

const HELP: &str = "Usage: ntfyctrl [--status | --handover on|off | --topic ID]

  --status         what NtfyCtrl's service is doing, as JSON (exit 3 when it isn't running)
  --handover on    the Ctrl apps hand their ntfy topics and background checks to NtfyCtrl
  --handover off   each Ctrl app listens and checks by itself again
  --topic ID       open the window at one of your topics' messages
  --tab NAME       open the window at a tab: overview, topics or history
";

fn print_status() -> i32 {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return 3 };
    let r = conn.call_sync(Some(ntfyctrl_common::bus_name()), ntfyctrl_common::OBJECT_PATH, ntfyctrl_common::INTERFACE, "Status", None, Some(glib::VariantTy::new("(s)").expect("type")), gio::DBusCallFlags::NO_AUTO_START, 3000, gio::Cancellable::NONE);
    match r.ok().and_then(|v| v.child_value(0).str().map(str::to_string)) {
        Some(s) => {
            let v: serde_json::Value = serde_json::from_str(&s).unwrap_or_default();
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or(s));
            0
        }
        None => {
            println!("{{\"running\": false, \"handover\": {}}}", daemon::handover());
            3
        }
    }
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--help") | Some("-h") => {
            print!("{HELP}");
            return glib::ExitCode::SUCCESS;
        }
        Some("--version") => {
            println!("ntfyctrl {}", env!("CARGO_PKG_VERSION"));
            return glib::ExitCode::SUCCESS;
        }
        Some("--status") => return glib::ExitCode::from(print_status() as u8),
        // Test runs only: removes the test instance's keyring items (app lock, topic logins).
        #[cfg(feature = "testhooks")]
        Some("--test-forget-keys") if test_mode() => {
            let topics = ntfyctrl_common::load_topics().topics;
            rt::rt().block_on(async move {
                data::lock::forget_test_items().await;
                for t in topics {
                    data::auth::forget(t.id).await;
                }
            });
            return glib::ExitCode::SUCCESS;
        }
        Some("--handover") => {
            let on = match args.get(2).map(String::as_str) {
                Some("on") => true,
                Some("off") => false,
                _ => {
                    eprint!("{HELP}");
                    return glib::ExitCode::from(2);
                }
            };
            let ok = daemon::set_handover(on);
            println!("hand-over {}{}", if on { "on" } else { "off" }, if ok { "" } else { " (couldn't change it)" });
            return if ok { glib::ExitCode::SUCCESS } else { glib::ExitCode::FAILURE };
        }
        _ => {}
    }
    let _ = rt::rt();
    gio::resources_register_include!("ntfyctrl.gresource").expect("bundled resources");
    let app = adw::Application::builder().application_id(app_id()).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.connect_startup(|app| {
        app::set(app);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display).add_resource_path("/com/vknxworks/NtfyCtrl/icons");
        }
        let s = data::settings::load();
        let theme = hook!("NTFYCTRL_THEME").unwrap_or(s.theme.clone());
        theme::init("/com/vknxworks/NtfyCtrl", &theme, s.wallpaper_colour, s.reduce_transparency);
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(|_, _| {
            if let Some(a) = app::get() {
                a.quit();
            }
        });
        app.add_action(&quit);
        app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
        daemon::watch();
    });
    app.connect_command_line(|app, cl| {
        let args: Vec<String> = cl.arguments().iter().skip(1).map(|a| a.to_string_lossy().to_string()).collect();
        let mut pending = None;
        if let Some(i) = args.iter().position(|a| a == "--topic") {
            pending = args.get(i + 1).cloned().map(ui::window::Pending::Topic);
        } else if let Some(i) = args.iter().position(|a| a == "--tab") {
            pending = args.get(i + 1).filter(|t| ["overview", "topics", "history"].contains(&t.as_str())).cloned().map(ui::window::Pending::Tab);
        }
        activate(app, pending);
        glib::ExitCode::SUCCESS
    });
    app.run_with_args(&args)
}

pub fn activate(app: &adw::Application, pending: Option<ui::window::Pending>) {
    let w = match ui::window::Window::current() {
        Some(w) => w,
        None => {
            let w = ui::window::Window::new(app);
            if let Some(p) = pending {
                w.queue(p);
            }
            w.start();
            w.present();
            return;
        }
    };
    w.present();
    if let Some(p) = pending {
        w.open(p);
    }
}
