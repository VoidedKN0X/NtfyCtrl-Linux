// SPDX-License-Identifier: GPL-3.0-only
//! The notifications on screen. A Ctrl app woken by NtfyCtrl may be gone again by the time you tap
//! its notification, so in hand-over mode the app gives its notifications to NtfyCtrl: the exact
//! org.freedesktop.Notifications Notify arguments GLib would have sent for it (app name, title,
//! body, actions, hints in GLib's order), plus what each action does. NtfyCtrl posts them, replaces
//! and withdraws them by the app's own id, and when you tap one, starts the app if needed and
//! activates the app's action, as GLib's own backend does inside a running app.
//!
//! What is on screen is kept in $XDG_RUNTIME_DIR, so a restarted service still knows its taps.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use ntfyctrl_common as common;
use serde::{Deserialize, Serialize};
use zbus::{OwnedVariant, Type};

use crate::core::Shared;
use crate::log;

const FDO: &str = "org.freedesktop.Notifications";
const FDO_PATH: &str = "/org/freedesktop/Notifications";

/// What a tap on one of the topics you added does.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Action {
    OpenUrl(String),
    OpenTopic(String),
    Http { method: String, url: String, headers: Vec<(String, String)>, body: String },
}

/// A notification for one of your own topics.
pub struct Spec {
    pub tag: String,
    pub summary: String,
    pub body: String,
    pub urgency: u8,
    pub category: Option<String>,
    pub default: Action,
    pub buttons: Vec<(String, Action)>,
}

/// What an action key on screen does.
#[derive(Serialize, Deserialize, Clone, Debug)]
enum Act {
    /// The app's action ("app.open") with its target (D-Bus encoded variant, hex).
    App { name: String, target: Option<String> },
    /// No default action: activate the app (GLib's g_application_activate).
    Activate,
    Own(Action),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Shown {
    app_id: String,
    tag: String,
    acts: Vec<(String, Act)>,
    /// Known from before the service (re)started: still good for its taps, but never replaced, as
    /// GLib in a new process wouldn't know it either (and it may be gone without our knowing).
    #[serde(default)]
    restored: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Screen {
    by_id: HashMap<u32, Shown>,
}

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Screen) -> R) -> R {
    let mut g = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Screen::default))
}

fn file() -> std::path::PathBuf {
    common::runtime_dir().join("on-screen.json")
}

/// At most this many notifications are remembered (a close we never heard of, while the service was
/// stopped, leaves an entry behind; ids only grow, so the oldest go first).
const KEEP: usize = 256;

pub fn load(_sh: &Arc<Shared>) {
    let mut s: Screen = common::intact::load(&file());
    trim(&mut s);
    for n in s.by_id.values_mut() {
        n.restored = true;
    }
    *SCREEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
}

fn trim(s: &mut Screen) {
    if s.by_id.len() > KEEP {
        let mut ids: Vec<u32> = s.by_id.keys().copied().collect();
        ids.sort_unstable();
        for id in &ids[..ids.len() - KEEP] {
            s.by_id.remove(id);
        }
    }
}

pub fn save(_sh: &Shared) {
    if let Some(b) = with(|s| {
        trim(s);
        serde_json::to_vec(&*s).ok()
    }) {
        let _ = common::intact::write(&file(), &b);
    }
}

pub fn on_screen() -> usize {
    with(|s| s.by_id.len())
}

/// The notification on screen under this app's id, for replacing it (as GLib does in one process).
fn find(app_id: &str, tag: &str) -> Option<u32> {
    with(|s| s.by_id.iter().find(|(_, n)| n.app_id == app_id && n.tag == tag && !n.restored).map(|(id, _)| *id))
}

/// Every notification under this app's id, also from before a restart (withdrawing).
fn find_all(app_id: &str, tag: &str) -> Vec<u32> {
    with(|s| s.by_id.iter().filter(|(_, n)| n.app_id == app_id && n.tag == tag).map(|(id, _)| *id).collect())
}

// ---------------------------------------------------------------- variants <-> hex

fn ctxt() -> zbus::wire::serialized::Context {
    zbus::wire::serialized::Context::new(zbus::wire::LE, 0)
}

fn encode(v: &OwnedVariant) -> Option<String> {
    // Wrapped in a variant, so the type travels with the value.
    let wrapped = zbus::Variant::Variant(Box::new(v.try_clone().ok()?.into()));
    let data = zbus::wire::to_bytes(ctxt(), &wrapped).ok()?;
    Some(data.bytes().iter().map(|b| format!("{b:02x}")).collect())
}

fn decode(hex: &str) -> Option<OwnedVariant> {
    let bytes: Vec<u8> = (0..hex.len()).step_by(2).filter_map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
    let data = zbus::wire::serialized::Data::new(bytes, ctxt());
    let (v, _): (zbus::Variant<'_>, usize) = data.deserialize().ok()?;
    let inner = match v {
        zbus::Variant::Variant(b) => *b,
        other => other,
    };
    OwnedVariant::try_from(inner).ok()
}

// ---------------------------------------------------------------- Notify with hints in order

/// a{sv} in the order given (GLib's builder order: desktop-entry, urgency, category, image-path).
pub struct Hints(pub Vec<(String, OwnedVariant)>);

impl Type for Hints {
    const SIGNATURE: &'static zbus::Signature = <HashMap<String, OwnedVariant> as Type>::SIGNATURE;
}

impl Serialize for Hints {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = ser.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

async fn notify(sh: &Shared, app_name: &str, replaces: u32, summary: &str, body: &str, actions: &[String], hints: Hints) -> Option<u32> {
    let r = sh.conn.call_method(Some(FDO), FDO_PATH, Some(FDO), "Notify", &(app_name, replaces, "", summary, body, actions, hints, -1i32)).await;
    match r {
        Ok(m) => m.body().deserialize::<u32>().ok(),
        Err(e) => {
            log::warn(&format!("couldn't post a notification: {e}"));
            None
        }
    }
}

async fn close(sh: &Shared, id: u32) {
    let _ = sh.conn.call_method(Some(FDO), FDO_PATH, Some(FDO), "CloseNotification", &(id,)).await;
}

// ---------------------------------------------------------------- a Ctrl app's notifications

pub struct AppNote {
    pub app_id: String,
    pub tag: String,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<String>,
    pub hints: Vec<(String, OwnedVariant)>,
    pub default_action: String,
    pub default_target: Option<OwnedVariant>,
    /// For each button, in order: its action name and target.
    pub buttons: Vec<(String, Option<OwnedVariant>)>,
}

/// Posts (or replaces) an app's notification; its id on screen, 0 when it couldn't be posted.
pub async fn post_app(sh: &Arc<Shared>, n: AppNote) -> u32 {
    let replaces = find(&n.app_id, &n.tag).unwrap_or(0);
    let mut acts = vec![];
    let mut keys = n.actions.chunks(2).map(|c| c[0].clone());
    if n.actions.first().map(String::as_str) == Some("default") {
        keys.next();
    }
    acts.push(("default".to_string(), if n.default_action.is_empty() { Act::Activate } else { Act::App { name: n.default_action.clone(), target: n.default_target.as_ref().and_then(encode) } }));
    for ((name, target), key) in n.buttons.iter().zip(keys) {
        acts.push((key, Act::App { name: name.clone(), target: target.as_ref().and_then(encode) }));
    }
    let Some(id) = notify(sh, &n.app_name, replaces, &n.summary, &n.body, &n.actions, Hints(n.hints)).await else { return 0 };
    with(|s| {
        s.by_id.remove(&replaces);
        s.by_id.insert(id, Shown { app_id: n.app_id.clone(), tag: n.tag.clone(), acts, restored: false });
    });
    save(sh);
    sh.with(|i| {
        if let Some(r) = i.app_rt.get_mut(&n.app_id) {
            r.notifications += 1;
        }
    });
    id
}

pub async fn withdraw_app(sh: &Arc<Shared>, app_id: &str, tag: &str) {
    let ids = find_all(app_id, tag);
    for id in &ids {
        close(sh, *id).await;
        with(|s| s.by_id.remove(id));
    }
    if !ids.is_empty() {
        save(sh);
    }
}

// ---------------------------------------------------------------- your own topics

pub async fn post_own(sh: &Arc<Shared>, sp: Spec) {
    let app_id = common::app_id().to_string();
    let replaces = find(&app_id, &sp.tag).unwrap_or(0);
    let mut actions = vec!["default".to_string(), String::new()];
    let mut acts = vec![("default".to_string(), Act::Own(sp.default.clone()))];
    for (i, (label, a)) in sp.buttons.iter().enumerate() {
        let key = format!("ntfyctrl-{i}");
        actions.push(key.clone());
        actions.push(label.clone());
        acts.push((key, Act::Own(a.clone())));
    }
    let mut hints: Vec<(String, OwnedVariant)> = vec![("desktop-entry".into(), OwnedVariant::from(zbus::Str::from(app_id.clone()))), ("urgency".into(), OwnedVariant::from(sp.urgency))];
    if let Some(c) = &sp.category {
        hints.push(("category".into(), OwnedVariant::from(zbus::Str::from(c.clone()))));
    }
    hints.push(("image-path".into(), OwnedVariant::from(zbus::Str::from(app_id.clone()))));
    let Some(id) = notify(sh, "NtfyCtrl", replaces, &sp.summary, &sp.body, &actions, Hints(hints)).await else { return };
    with(|s| {
        s.by_id.remove(&replaces);
        s.by_id.insert(id, Shown { app_id, tag: sp.tag, acts, restored: false });
    });
    save(sh);
}

// ---------------------------------------------------------------- taps

pub fn spawn_listener(sh: &Arc<Shared>) {
    let sh = sh.clone();
    tokio::spawn(async move {
        let rule = match zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(FDO).interface(FDO).path(FDO_PATH).build() {
            Ok(r) => r,
            Err(e) => {
                log::warn(&format!("can't watch notifications: {e}"));
                return;
            }
        };
        let Ok(mut stream) = zbus::MessageStream::for_match_rule(rule, &sh.conn, std::num::NonZeroUsize::new(64)).await else {
            log::warn("can't watch notifications");
            return;
        };
        while let Some(Ok(msg)) = stream.next().await {
            let h = msg.header();
            let member = h.member().map(|m| m.to_string()).unwrap_or_default();
            match member.as_str() {
                "ActionInvoked" => {
                    if let Ok((id, key)) = msg.body().deserialize::<(u32, String)>() {
                        let sh2 = sh.clone();
                        tokio::spawn(async move { invoked(&sh2, id, key).await });
                    }
                }
                "NotificationClosed" => {
                    if let Ok((id, _)) = msg.body().deserialize::<(u32, u32)>() {
                        if with(|s| s.by_id.remove(&id)).is_some() {
                            save(&sh);
                        }
                    }
                }
                _ => {}
            }
        }
    });
}

/// A tap on action `key` of notification `id`; false when it isn't one of ours.
pub async fn invoked(sh: &Arc<Shared>, id: u32, key: String) -> bool {
    let Some(n) = with(|s| s.by_id.get(&id).cloned()) else { return false };
    invoke(sh, id, n, key).await;
    true
}

async fn invoke(sh: &Arc<Shared>, id: u32, n: Shown, key: String) {
    let Some(act) = n.acts.iter().find(|(k, _)| *k == key).map(|(_, a)| a.clone()) else {
        log::debug("a tap on an action this notification doesn't have");
        return;
    };
    let done = match act {
        Act::App { name, target } => match name.strip_prefix("app.") {
            Some(action) => {
                let target = target.as_deref().and_then(decode);
                crate::apps::activate_action(sh, &n.app_id, action, target).await
            }
            None => false,
        },
        Act::Activate => crate::apps::activate(sh, &n.app_id).await,
        Act::Own(a) => {
            run_own(sh, a).await;
            true
        }
    };
    // As GLib: once an action ran, the notification is done with (Phosh closes it too).
    if done && with(|s| s.by_id.remove(&id)).is_some() {
        save(sh);
    }
}

fn open_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    for prog in ["gio", "xdg-open"] {
        let mut c = std::process::Command::new(prog);
        if prog == "gio" {
            c.arg("open");
        }
        if c.arg(url).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn().map(crate::apps::reap).is_ok() {
            return;
        }
    }
}

async fn run_own(sh: &Arc<Shared>, a: Action) {
    match a {
        Action::OpenUrl(u) => open_url(&u),
        Action::OpenTopic(t) => crate::apps::open_window(&t),
        Action::Http { method, url, headers, body } => {
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return;
            }
            let m = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::POST);
            let http = if matches!(m, reqwest::Method::GET | reqwest::Method::HEAD) { &sh.http } else { &sh.changes };
            let mut r = http.request(m, &url).timeout(std::time::Duration::from_secs(20)).body(body);
            for (k, v) in headers {
                r = r.header(k, v);
            }
            if let Err(e) = r.send().await {
                log::warn(&format!("a notification's action failed: {}", if e.is_timeout() { "timeout" } else if e.is_redirect() { "the server sent it on to another address" } else { "network error" }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_round_trip() {
        let v = OwnedVariant::from(zbus::Str::from("activity"));
        let hex = encode(&v).unwrap();
        assert_eq!(decode(&hex).unwrap(), v);
        let t = OwnedVariant::try_from(zbus::Variant::from(("cam".to_string(), 1.5f64, "id".to_string()))).unwrap();
        assert_eq!(decode(&encode(&t).unwrap()).unwrap(), t);
    }
}
