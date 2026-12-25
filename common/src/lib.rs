// SPDX-License-Identifier: GPL-3.0-only
//! What the NtfyCtrl daemon (ntfyctrld) and its window (ntfyctrl) share: where things are kept,
//! the registration a Ctrl app drops into `apps.d`, the extra topics you add yourself, and the
//! daemon's status as its D-Bus API reports it.
//!
//! Nothing secret is in these files: a login for a topic lives in the keyring, and the files
//! only say which keyring item holds it.

pub mod intact;

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const APP_ID: &str = "com.vknxworks.NtfyCtrl";
pub const OBJECT_PATH: &str = "/com/vknxworks/NtfyCtrl";
pub const INTERFACE: &str = "com.vknxworks.NtfyCtrl1";

/// NTFYCTRL_TEST=1: a separate instance for testing, with its own bus name, keyring items and
/// (with XDG_* pointed at temporary folders) its own files. Ctrl apps in their own test mode talk
/// to this one.
pub fn test_mode() -> bool {
    #[cfg(not(feature = "testhooks"))]
    return false;
    #[cfg(feature = "testhooks")]
    std::env::var_os("NTFYCTRL_TEST").is_some_and(|v| !v.is_empty() && v != "0")
}

/// The app id (the window's, the keyring items' "application", the desktop entry of NtfyCtrl's
/// own notifications): com.vknxworks.NtfyCtrl, or …NtfyCtrl.Test.
pub fn app_id() -> &'static str {
    if test_mode() { "com.vknxworks.NtfyCtrl.Test" } else { APP_ID }
}

/// The service's bus name: com.vknxworks.NtfyCtrl.Daemon (…NtfyCtrl.Test.Daemon). Not the app id:
/// that one belongs to the window's GApplication.
pub fn bus_name() -> &'static str {
    if test_mode() { "com.vknxworks.NtfyCtrl.Test.Daemon" } else { "com.vknxworks.NtfyCtrl.Daemon" }
}

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() && PathBuf::from(&v).is_absolute() => PathBuf::from(v),
        _ => PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into())).join(fallback),
    }
}

/// ~/.config/ntfyctrl
pub fn config_dir() -> PathBuf {
    env_dir("XDG_CONFIG_HOME", ".config").join("ntfyctrl")
}

/// ~/.config/ntfyctrl/apps.d: one `<app id>.json` per Ctrl app that hands its ntfy topics over.
pub fn apps_dir() -> PathBuf {
    config_dir().join("apps.d")
}

/// The switch: while this file exists (and ntfyctrld is installed), Ctrl apps hand their ntfy
/// topics and background checks to NtfyCtrl instead of running in the background themselves.
pub fn handover_file() -> PathBuf {
    config_dir().join("handover")
}

/// ~/.config/ntfyctrl/topics.json: the extra topics you subscribe to in NtfyCtrl itself.
pub fn topics_file() -> PathBuf {
    config_dir().join("topics.json")
}

/// ~/.config/ntfyctrl/settings.json: NtfyCtrl's own settings (look, lock, history).
pub fn settings_file() -> PathBuf {
    config_dir().join("settings.json")
}

/// ~/.local/state/ntfyctrl: where each topic got to (for `since=`), never message contents.
pub fn state_dir() -> PathBuf {
    env_dir("XDG_STATE_HOME", ".local/state").join("ntfyctrl")
}

/// $XDG_RUNTIME_DIR/ntfyctrl: the notifications on screen now (gone with the session).
pub fn runtime_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v).join(if test_mode() { "ntfyctrl-test" } else { "ntfyctrl" }),
        _ => state_dir().join("run"),
    }
}

/// Writes `bytes` to `path` atomically, readable by you only.
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(d) = path.parent() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(d)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all().ok();
    }
    std::fs::rename(&tmp, path)
}

// ---------------------------------------------------------------- a Ctrl app's registration

/// Where the daemon finds a topic's login: the keyring item with these attributes (its secret is
/// the whole Authorization header value, "Bearer tk_…" or "Basic …").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct AuthRef {
    /// Extra attributes besides application = com.vknxworks.NtfyCtrl and kind = "ntfy-auth".
    pub attributes: BTreeMap<String, String>,
}

/// One ntfy topic on one server.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Subscription {
    /// https://ntfy.example.org (no trailing slash, no topic)
    pub server: String,
    pub topic: String,
    pub auth: Option<AuthRef>,
}

impl Subscription {
    /// "server/topic", the key a topic's progress is kept under.
    pub fn key(&self) -> String {
        format!("{}/{}", norm_server(&self.server), self.topic)
    }
}

/// "https://ntfy.sh/", "ntfy.sh" → "https://ntfy.sh"
pub fn norm_server(s: &str) -> String {
    let s = s.trim().trim_end_matches('/');
    if s.starts_with("http://") || s.starts_with("https://") { s.to_string() } else { format!("https://{s}") }
}

/// Splits a push address ("https://ntfy.sh/mytopic") into server and topic.
pub fn split_endpoint(endpoint: &str) -> Option<(String, String)> {
    let e = endpoint.trim().trim_end_matches('/');
    let (scheme, rest) = e.split_once("://")?;
    let (host, path) = rest.split_once('/')?;
    let topic = path.rsplit('/').next()?.to_string();
    let base = path.rsplit_once('/').map(|(b, _)| format!("/{b}")).unwrap_or_default();
    topic_ok(&topic).then(|| (format!("{scheme}://{host}{base}"), topic))
}

/// ntfy's topic names: 1-64 of A-Z a-z 0-9 _ -
pub fn topic_ok(t: &str) -> bool {
    !t.is_empty() && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A category of an app's notifications, for showing in NtfyCtrl (the app decides what it posts).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Category {
    pub id: String,
    pub label: String,
    pub on: bool,
}

/// Another background check of the app with its own interval (TrueCtrl's disk health), woken with
/// {"trigger":"check","kind":"<kind>"}.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ExtraCheck {
    pub kind: String,
    /// Every this many minutes (0: see `daily_at_min`).
    pub every_min: u32,
    pub first_check_after_s: u32,
    /// Once a day at this local time (minutes after midnight), when `every_min` is 0.
    pub daily_at_min: Option<u32>,
}

/// What a Ctrl app hands over, in ~/.config/ntfyctrl/apps.d/<app id>.json (written by the app).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct AppReg {
    pub version: u32,
    /// com.vknxworks.ArrCtrl (…ArrCtrl.Test for a test instance)
    pub app_id: String,
    /// "ArrCtrl"
    pub name: String,
    /// The app's executable; started with --gapplication-service when it isn't running.
    pub exec: String,
    /// Extra environment for starting it (a test instance's own folders and test switch).
    pub env: BTreeMap<String, String>,
    /// The app's notifications are on at all.
    pub enabled: bool,
    /// Its ntfy topics: every message on one wakes the app ("ntfyctrl" action, trigger "push").
    pub subscriptions: Vec<Subscription>,
    /// Background checks every this many minutes (0: none), as the app did with its own timer.
    pub check_every_min: u32,
    /// The first check this many seconds after login (0: at the first interval).
    pub first_check_after_s: u32,
    /// More checks with intervals of their own.
    pub extra_checks: Vec<ExtraCheck>,
    /// A push wakes the app at most once in this many seconds; pushes in between are dropped, as
    /// the app's own stream did (0: every push).
    pub push_min_gap_s: u32,
    /// The app still runs in the background itself for something only it can do (an open
    /// connection, a timer, a progress notification): NtfyCtrl starts it at login with
    /// `background_args` and keeps it running, and hands it the pushes.
    pub resident: bool,
    pub background_args: Vec<String>,
    /// The app's own notification categories and whether each is on (shown in NtfyCtrl).
    pub categories: Vec<Category>,
    /// The detailed action that opens the app's notification settings ("app.open::notifications").
    pub settings_action: String,
    /// When the app last wrote this (seconds).
    pub updated: i64,
}

impl AppReg {
    pub const VERSION: u32 = 1;
}

// ---------------------------------------------------------------- extra topics

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Topic {
    /// Random id (also the keyring attribute "topic" of its login).
    pub id: String,
    pub server: String,
    pub topic: String,
    /// Shown instead of the topic name.
    pub display_name: String,
    /// Has a login in the keyring.
    pub has_auth: bool,
    /// Messages below this ntfy priority (1-5) are kept in the history but not notified.
    pub min_priority: u8,
    /// Muted: kept in the history, never notified.
    pub muted: bool,
    pub enabled: bool,
    /// When it was added (seconds): older messages are never notified.
    pub added: i64,
}

impl Topic {
    pub fn subscription(&self) -> Subscription {
        Subscription {
            server: norm_server(&self.server),
            topic: self.topic.clone(),
            auth: self.has_auth.then(|| AuthRef { attributes: BTreeMap::from([("topic".to_string(), self.id.clone())]) }),
        }
    }
    pub fn title(&self) -> &str {
        if self.display_name.trim().is_empty() { &self.topic } else { self.display_name.trim() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Topics {
    pub topics: Vec<Topic>,
}

pub fn load_topics() -> Topics {
    // What can't be read costs only itself, and a copy of the whole file is kept.
    intact::load(&topics_file())
}

pub fn save_topics(t: &Topics) -> std::io::Result<()> {
    intact::write(&topics_file(), &serde_json::to_vec_pretty(t).unwrap_or_default())
}

pub fn load_apps() -> Vec<AppReg> {
    load_apps_checked().0
}

/// The apps, and whether every registration could be read. When not, an app that isn't in the list may still
/// be handed over: nothing of it is forgotten.
pub fn load_apps_checked() -> (Vec<AppReg>, bool) {
    apps_in(&apps_dir())
}

fn apps_in(dir: &std::path::Path) -> (Vec<AppReg>, bool) {
    let mut out = vec![];
    let mut all = true;
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => return (out, e.kind() == std::io::ErrorKind::NotFound),
    };
    for e in rd {
        let Ok(e) = e else {
            all = false;
            continue;
        };
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        match std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<AppReg>(&b).ok()) {
            // The file name must be the app id: one app can't speak for another.
            Some(r) if p.file_stem().and_then(|s| s.to_str()) == Some(r.app_id.as_str()) && app_id_ok(&r.app_id) => out.push(r),
            Some(_) => {}
            None => all = false,
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    (out, all)
}

/// Only the Ctrl series hands over: com.vknxworks.<Name>[.Test]
pub fn app_id_ok(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("com.vknxworks.") else { return false };
    let rest = rest.strip_suffix(".Test").unwrap_or(rest);
    !rest.is_empty() && rest.len() <= 40 && rest.chars().all(|c| c.is_ascii_alphanumeric())
}

// ---------------------------------------------------------------- status (D-Bus Status())

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct StreamStatus {
    pub server: String,
    pub topics: Vec<String>,
    /// "connected", "connecting", "waiting" (for the network or a retry), "failed"
    pub state: String,
    pub since: i64,
    pub last_message: i64,
    pub reconnects: u32,
    pub error: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct AppStatus {
    pub app_id: String,
    pub name: String,
    pub enabled: bool,
    pub resident: bool,
    pub running: bool,
    pub topics: usize,
    pub check_every_min: u32,
    /// The next check of any kind (seconds).
    pub next_check: i64,
    pub last_wake: i64,
    pub wakes: u32,
    pub notifications: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Status {
    pub version: String,
    pub pid: u32,
    pub started: i64,
    pub handover: bool,
    pub online: bool,
    pub streams: Vec<StreamStatus>,
    pub apps: Vec<AppStatus>,
    pub topics: usize,
    pub rss_kb: u64,
    pub on_screen: usize,
}

/// One message as kept in the daemon's (in-memory) history.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct HistoryItem {
    pub id: String,
    pub time: i64,
    /// "server/topic"
    pub key: String,
    pub topic: String,
    /// The Ctrl app it went to, or "" for one of your own topics.
    pub app_id: String,
    pub title: String,
    pub message: String,
    pub priority: u8,
    pub tags: Vec<String>,
    pub click: String,
    /// "notified", "woke", "throttled", "muted", "filtered"
    pub outcome: String,
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registration_that_cant_be_read_is_known() {
        let d = std::env::temp_dir().join(format!("ntfyctrl-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(apps_in(&d).1, "no folder: no apps");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("com.vknxworks.ArrCtrl.json"), r#"{"app_id": "com.vknxworks.ArrCtrl", "name": "ArrCtrl"}"#).unwrap();
        // Another app's name: left out, but it was read.
        std::fs::write(d.join("com.vknxworks.PaperCtrl.json"), r#"{"app_id": "com.vknxworks.ArrCtrl"}"#).unwrap();
        let (apps, all) = apps_in(&d);
        assert!(apps.len() == 1 && all);
        std::fs::write(d.join("com.vknxworks.ProxCtrl.json"), "{\"app_id").unwrap();
        let (apps, all) = apps_in(&d);
        assert!(apps.len() == 1 && !all);
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::write(&d, "").unwrap();
        assert!(!apps_in(&d).1, "a folder that can't be listed");
        std::fs::remove_file(&d).unwrap();
    }

    #[test]
    fn endpoints() {
        assert_eq!(split_endpoint("https://ntfy.sh/upAbc123"), Some(("https://ntfy.sh".into(), "upAbc123".into())));
        assert_eq!(split_endpoint("https://example.org/ntfy/topic_1/"), Some(("https://example.org/ntfy".into(), "topic_1".into())));
        assert_eq!(split_endpoint("https://ntfy.sh"), None);
        assert_eq!(split_endpoint("https://ntfy.sh/a b"), None);
        assert_eq!(norm_server("ntfy.sh/"), "https://ntfy.sh");
    }

    #[test]
    fn app_ids() {
        assert!(app_id_ok("com.vknxworks.ArrCtrl"));
        assert!(app_id_ok("com.vknxworks.ArrCtrl.Test"));
        assert!(!app_id_ok("com.example.Evil"));
        assert!(!app_id_ok("com.vknxworks.../x"));
    }
}
