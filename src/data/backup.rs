// SPDX-License-Identifier: GPL-3.0-only
//! Backing up and restoring NtfyCtrl's settings as a JSON file: the look, the app lock's "Lock
//! again" time and your own topics (server, topic, name, filters). Never in the file: topic logins,
//! the app PIN, the message history, or anything the Ctrl apps hand over (they keep their own).

use ntfyctrl_common::{self as common, Topic};
use serde::{Deserialize, Serialize};

use crate::data::settings::{self, Settings};

pub const FORMAT: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Contents {
    pub app: String,
    pub format: u32,
    pub created_at: String,
    pub settings: Option<Settings>,
    pub topics: Vec<Topic>,
}

#[derive(Debug, PartialEq)]
pub enum BackupError {
    NotValid,
    TooNew,
}

pub fn export(now: &str) -> String {
    let topics = common::load_topics().topics.into_iter().map(|mut t| {
        // Whether it has a login travels; the login itself doesn't.
        t.has_auth = false;
        t
    });
    let c = Contents { app: "NtfyCtrl".into(), format: FORMAT, created_at: now.to_string(), settings: Some(settings::load()), topics: topics.collect() };
    serde_json::to_string_pretty(&c).unwrap_or_default()
}

pub fn parse(text: &str) -> Result<Contents, BackupError> {
    let c: Contents = serde_json::from_str(text).map_err(|_| BackupError::NotValid)?;
    if c.app != "NtfyCtrl" {
        return Err(BackupError::NotValid);
    }
    if c.format > FORMAT {
        return Err(BackupError::TooNew);
    }
    Ok(c)
}

pub struct Restored {
    /// False: the topics couldn't be written (a full phone).
    pub saved: bool,
    pub topics_added: usize,
    pub topics_kept: usize,
}

/// Replaces the settings (the lock never waits longer than now) and adds the topics that aren't
/// here yet. Topics with a login need it typed again.
pub fn restore(c: &Contents) -> Restored {
    if let Some(s) = &c.settings {
        let cur = settings::load();
        let mut new = s.clone();
        let stricter = |a: i64, b: i64| if a < 0 { b } else if b < 0 { a } else { a.min(b) };
        new.lock_timeout = stricter(cur.lock_timeout, s.lock_timeout);
        settings::save(&new);
    }
    let mut mine = common::load_topics();
    let (mut added, mut kept) = (0, 0);
    for t in &c.topics {
        if !common::topic_ok(&t.topic) || t.server.trim().is_empty() {
            continue;
        }
        let exists = mine.topics.iter().any(|m| common::norm_server(&m.server) == common::norm_server(&t.server) && m.topic == t.topic);
        if exists {
            kept += 1;
            continue;
        }
        let mut n = t.clone();
        n.id = crate::ui::topics::new_id();
        n.has_auth = false;
        // Only what arrives from now on is news.
        n.added = common::now();
        mine.topics.push(n);
        added += 1;
    }
    let saved = added == 0 || common::save_topics(&mine).is_ok();
    Restored { saved, topics_added: added, topics_kept: kept }
}
