// SPDX-License-Identifier: GPL-3.0-only
//! A topic's login from the keyring (org.freedesktop.secrets, gnome-keyring), looked up by
//! attributes: application = com.vknxworks.NtfyCtrl, kind = ntfy-auth, plus the topic's own. The
//! secret is the whole Authorization header value. Read only when a stream connects, never written
//! to disk, never logged. NtfyCtrl's window (and a Ctrl app that needs one) puts it there.

use std::collections::HashMap;

use ntfyctrl_common::{self as common, AuthRef};
use zbus::{OwnedObjectPath, OwnedVariant};

const SS: &str = "org.freedesktop.secrets";
const SS_PATH: &str = "/org/freedesktop/secrets";
const SERVICE: &str = "org.freedesktop.Secret.Service";

pub async fn lookup(conn: &zbus::Connection, auth: &AuthRef) -> Option<String> {
    // A keyring that doesn't answer (a stuck service, a prompt nobody sees) gives up after 15 s:
    // the same as no login (the stream retries later).
    tokio::time::timeout(std::time::Duration::from_secs(15), lookup_now(conn, auth)).await.ok().flatten()
}

async fn lookup_now(conn: &zbus::Connection, auth: &AuthRef) -> Option<String> {
    let mut attrs: HashMap<String, String> = auth.attributes.clone().into_iter().collect();
    attrs.insert("application".into(), common::app_id().into());
    attrs.insert("kind".into(), "ntfy-auth".into());
    let r = conn.call_method(Some(SS), SS_PATH, Some(SERVICE), "SearchItems", &(attrs,)).await.ok()?;
    let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = r.body().deserialize().ok()?;
    let mut items = unlocked;
    if items.is_empty() && !locked.is_empty() {
        // Unlocking may need a prompt, which a background service can't show: only take what
        // unlocks without one (the login keyring is unlocked at login).
        let r = conn.call_method(Some(SS), SS_PATH, Some(SERVICE), "Unlock", &(locked,)).await.ok()?;
        let (done, _prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = r.body().deserialize().ok()?;
        items = done;
    }
    let mut best = None;
    let several = items.len() > 1;
    for i in items {
        let at = if several { written(conn, &i).await } else { (false, 0) };
        if best.as_ref().is_none_or(|(b, _)| at > *b) {
            best = Some((at, i));
        }
    }
    let item = best?.1;
    let r = conn.call_method(Some(SS), SS_PATH, Some(SERVICE), "OpenSession", &("plain", OwnedVariant::from(zbus::Str::from("")))).await.ok()?;
    let (_out, session): (OwnedVariant, OwnedObjectPath) = r.body().deserialize().ok()?;
    let r = conn.call_method(Some(SS), item.as_str(), Some("org.freedesktop.Secret.Item"), "GetSecret", &(session.clone(),)).await;
    let _ = conn.call_method(Some(SS), session.as_str(), Some("org.freedesktop.Secret.Session"), "Close", &()).await;
    let (_s, _params, value, _ctype): (OwnedObjectPath, Vec<u8>, Vec<u8>, String) = r.ok()?.body().deserialize().ok()?;
    let v = String::from_utf8(value).ok()?;
    let v = v.trim().to_string();
    // A header value: no line breaks.
    (!v.is_empty() && !v.contains(['\r', '\n'])).then_some(v)
}

/// With several items for one topic (an earlier version could leave one beside the new one, after the phone's
/// keyring service changed) the login saved last counts, as in the window (newest_first in guard.rs): one without
/// xdg:schema was written later than one that has it, by such a version; else the newest.
async fn written(conn: &zbus::Connection, item: &OwnedObjectPath) -> (bool, u64) {
    let get = async |name: &str| -> Option<OwnedVariant> { conn.call_method(Some(SS), item.as_str(), Some("org.freedesktop.DBus.Properties"), "Get", &("org.freedesktop.Secret.Item", name)).await.ok()?.body().deserialize().ok() };
    let labels: HashMap<String, String> = match get("Attributes").await {
        Some(v) => v.try_into().unwrap_or_default(),
        None => HashMap::new(),
    };
    let modified = match get("Modified").await {
        Some(v) => v.try_into().unwrap_or(0),
        None => 0,
    };
    (!labels.is_empty() && !labels.contains_key("xdg:schema"), modified)
}
