// SPDX-License-Identifier: GPL-3.0-only
//! A topic's login in the keyring, where the service finds it when it connects: the whole
//! Authorization header ("Bearer tk_…", or "Basic …" for a user and password), in an item with
//! application = com.vknxworks.NtfyCtrl, kind = ntfy-auth, topic = the topic's id. It never goes
//! into a file, a backup or a log.

use base64::Engine;

use super::guard::{self, Secret};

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

/// Keyring calls give up after this: a keyring that never answers must not leave the app waiting for ever. Every step
/// has its own limit in guard.rs: 15 s for an answer, two minutes for the question about the keyring's password, so there
/// is time to type it. (15 s for all of it closed that question under who was still typing.)
const KEYRING_WAIT: std::time::Duration = std::time::Duration::from_secs(150);

/// One keyring request about a topic's login, through the app's one keyring function (guard.rs). Err: no answer
/// within [KEYRING_WAIT], or it couldn't do it. Only for what the person asked for: it may bring up the keyring's prompt.
async fn ask(topic_id: &str, what: Secret) -> Result<(), ()> {
    guard::ask_again();
    let work = guard::keyring_of(ntfyctrl_common::app_id(), "ntfy-auth", Some(("topic", topic_id)), what);
    tokio::time::timeout(KEYRING_WAIT, work).await.map_err(|_| ())?.map(|_| ())
}

/// Does the keyring answer?
pub async fn reachable(topic_id: String) -> bool {
    ask(&topic_id, Secret::Get).await.is_ok()
}

/// Saves (replaces) a topic's login. False when the keyring couldn't take it.
pub async fn save(topic_id: String, login: Login) -> bool {
    ask(&topic_id, Secret::Put { label: "NtfyCtrl topic login".into(), value: login.header().into_bytes() }).await.is_ok()
}

pub async fn forget(topic_id: String) {
    let _ = ask(&topic_id, Secret::Delete).await;
}
