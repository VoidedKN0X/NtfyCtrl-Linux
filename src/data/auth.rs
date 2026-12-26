// SPDX-License-Identifier: GPL-3.0-only
//! A topic's login in the keyring, where the service finds it when it connects: the whole
//! Authorization header ("Bearer tk_…", or "Basic …" for a user and password), in an item with
//! application = com.vknxworks.NtfyCtrl, kind = ntfy-auth, topic = the topic's id. It never goes
//! into a file, a backup or a log.

use std::collections::HashMap;

use base64::Engine;

fn attrs(topic_id: &str) -> HashMap<&'static str, String> {
    HashMap::from([("application", ntfyctrl_common::app_id().to_string()), ("kind", "ntfy-auth".to_string()), ("topic", topic_id.to_string())])
}

/// What the person typed: an access token, or a user name and password.
#[derive(Clone, Debug, PartialEq)]
pub enum Login {
    Token(String),
    Basic(String, String),
}

impl Login {
    pub fn header(&self) -> String {
        match self {
            Login::Token(t) => format!("Bearer {}", t.trim()),
            Login::Basic(u, p) => format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{}:{p}", u.trim()))),
        }
    }
}

/// The keyring; None when it doesn't answer.
pub async fn keyring() -> Option<oo7::Keyring> {
    // A keyring service that never answers (or waits on a prompt nobody sees) must not hang the
    // app: 15 seconds, then without it.
    let wait = std::time::Duration::from_secs(15);
    let kr = tokio::time::timeout(wait, oo7::Keyring::new()).await.ok()?.ok()?;
    let _ = tokio::time::timeout(wait, kr.unlock()).await;
    Some(kr)
}

/// Saves (replaces) a topic's login. False when the keyring couldn't take it.
pub async fn save(topic_id: String, login: Login) -> bool {
    let Some(kr) = keyring().await else { return false };
    kr.create_item("NtfyCtrl topic login", &attrs(&topic_id), login.header().into_bytes(), true).await.is_ok()
}

pub async fn forget(topic_id: String) {
    if let Some(kr) = keyring().await {
        forget_in(kr, topic_id).await;
    }
}

/// The same with a keyring that answered.
pub async fn forget_in(kr: oo7::Keyring, topic_id: String) {
    let _ = kr.delete(&attrs(&topic_id)).await;
}
