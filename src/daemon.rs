// SPDX-License-Identifier: GPL-3.0-only
//! The window's side of NtfyCtrl's service (ntfyctrld, see daemon/): its status and history over
//! D-Bus, its Changed signal, starting it, starting it at login (a systemd user service), and the
//! switch that hands the Ctrl apps over to it.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use ntfyctrl_common::{self as common, HistoryItem, Status};

const UNIT: &str = "ntfyctrl.service";

fn bus() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()
}

async fn call(method: &str, args: Option<glib::Variant>, reply: Option<&glib::VariantTy>, timeout_ms: i32) -> Option<glib::Variant> {
    let conn = bus()?;
    conn.call_future(Some(common::bus_name()), common::OBJECT_PATH, common::INTERFACE, method, args.as_ref(), reply, gio::DBusCallFlags::NO_AUTO_START, timeout_ms).await.ok()
}

/// The service's status; None when it isn't running.
pub async fn status() -> Option<Status> {
    let v = call("Status", None, Some(glib::VariantTy::new("(s)").expect("type")), 3000).await?;
    serde_json::from_str(v.child_value(0).str()?).ok()
}

/// The newest messages first.
pub async fn history(limit: u32) -> Vec<HistoryItem> {
    let Some(v) = call("History", Some((limit,).to_variant()), Some(glib::VariantTy::new("(s)").expect("type")), 3000).await else { return vec![] };
    v.child_value(0).str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
}

pub async fn clear_history() {
    let _ = call("ClearHistory", None, None, 3000).await;
}

pub async fn check_now(app_id: &str) -> bool {
    call("CheckNow", Some((app_id,).to_variant()), None, 5000).await.is_some()
}

/// Publishes a test message to one of your topics (through the service, with the topic's login).
pub async fn send_test(topic_id: &str, message: &str) -> bool {
    call("SendTest", Some((topic_id, message).to_variant()), Some(glib::VariantTy::new("(b)").expect("type")), 25_000).await.and_then(|v| v.child_value(0).get::<bool>()).unwrap_or(false)
}

/// Asks the service to read the config folder again (it notices changes by itself too).
pub fn reload() {
    if let Some(conn) = bus() {
        conn.call(Some(common::bus_name()), common::OBJECT_PATH, common::INTERFACE, "Reload", None, None, gio::DBusCallFlags::NO_AUTO_START, 2000, gio::Cancellable::NONE, |_| {});
    }
}

thread_local! {
    static LISTENERS: RefCell<Vec<std::rc::Weak<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    static PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Calls `f` (at most every half second) when the service says something changed, or when it starts
/// or stops, while `owner` is alive.
/// `owner` keeps `f` (it goes with `owner`'s screen), the list only a weak reference.
pub fn on_changed(owner: &impl IsA<gtk::Widget>, f: impl Fn() + 'static) {
    let f: Rc<dyn Fn()> = Rc::new(f);
    let weak = crate::ui::release::tie(owner, f);
    LISTENERS.with(|l| l.borrow_mut().push(weak));
}

fn fire() {
    if PENDING.with(|p| p.replace(true)) {
        return;
    }
    glib::timeout_add_local_once(std::time::Duration::from_millis(500), || {
        PENDING.with(|p| p.set(false));
        let list: Vec<Rc<dyn Fn()>> = LISTENERS.with(|l| {
            let mut l = l.borrow_mut();
            l.retain(|f| f.strong_count() > 0);
            l.iter().filter_map(|f| f.upgrade()).collect()
        });
        for f in list {
            f();
        }
    });
}

/// Call once at start-up: follows the service's Changed signal and its coming and going.
pub fn watch() {
    let Some(conn) = bus() else { return };
    #[allow(deprecated)]
    let _ = conn.signal_subscribe(Some(common::bus_name()), Some(common::INTERFACE), Some("Changed"), Some(common::OBJECT_PATH), None, gio::DBusSignalFlags::NONE, |_, _, _, _, _, _| fire());
    #[allow(deprecated)]
    let _ = conn.signal_subscribe(Some("org.freedesktop.DBus"), Some("org.freedesktop.DBus"), Some("NameOwnerChanged"), Some("/org/freedesktop/DBus"), Some(common::bus_name()), gio::DBusSignalFlags::NONE, |_, _, _, _, _, _| fire());
}

// ---------------------------------------------------------------- the service itself

fn ntfyctrld() -> std::path::PathBuf {
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ntfyctrld")));
    here.filter(|p| p.is_file()).unwrap_or_else(|| "ntfyctrld".into())
}

pub fn installed() -> bool {
    ntfyctrld().is_file() || glib::find_program_in_path("ntfyctrld").is_some()
}

fn unit_installed() -> bool {
    glib::user_config_dir().join("systemd/user").join(UNIT).is_file() || std::path::Path::new("/usr/lib/systemd/user").join(UNIT).is_file()
}

fn systemctl(args: &[&str]) -> bool {
    std::process::Command::new("systemctl").arg("--user").args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// Starts at login (the systemd user service is enabled). A test instance never does.
pub fn starts_at_login() -> bool {
    !common::test_mode() && unit_installed() && systemctl(&["is-enabled", "--quiet", UNIT])
}

/// Turns starting at login on (and starts it now) or off (and stops it).
pub fn set_starts_at_login(on: bool) -> bool {
    if common::test_mode() || !unit_installed() {
        return false;
    }
    if on { systemctl(&["enable", "--now", UNIT]) } else { systemctl(&["disable", "--now", UNIT]) }
}

/// Starts the service now: through systemd when its unit is there, else on its own.
pub fn start() -> bool {
    if !common::test_mode() && unit_installed() && systemctl(&["start", UNIT]) {
        return true;
    }
    let mut c = std::process::Command::new(ntfyctrld());
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    use std::os::unix::process::CommandExt;
    c.process_group(0);
    match c.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

/// The Ctrl apps hand their background notifications over to NtfyCtrl.
pub fn handover() -> bool {
    common::handover_file().exists()
}

/// Switches the hand-over on or off. Each Ctrl app follows the next time it starts (at the latest
/// at the next login).
pub fn set_handover(on: bool) -> bool {
    let f = common::handover_file();
    let ok = if on { common::write_private(&f, b"Ctrl apps hand their ntfy topics and background checks to NtfyCtrl while this file exists.\n").is_ok() } else { std::fs::remove_file(&f).is_ok() || !f.exists() };
    reload();
    ok
}
