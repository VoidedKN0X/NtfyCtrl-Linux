// SPDX-License-Identifier: GPL-3.0-only
//! The service's state: registrations, extra topics, where each topic got to, the streams, the
//! history and the per-app counters. One `Shared` behind an Arc; the inner state is a plain mutex
//! that is never held across an await (the runtime is single-threaded anyway).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use ntfyctrl_common::{self as common, AppReg, HistoryItem, Topic};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};

use crate::{log, streams};

/// How many messages the history keeps (in memory only: nothing a message says is written to disk).
pub const HISTORY: usize = 200;
/// Message ids remembered per topic, so a reconnect with since= never notifies one twice.
const RECENT_IDS: usize = 64;

/// Where one topic got to.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Progress {
    /// Server time of the newest message seen.
    pub last_time: i64,
    /// Server time up to which everything is known to have arrived (a keepalive on a live stream).
    pub floor: i64,
    /// The newest message ids.
    pub recent: VecDeque<String>,
}

impl Progress {
    /// Where a reconnect asks the server to start (since=).
    pub fn since(&self) -> i64 {
        self.last_time.max(self.floor)
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SavedState {
    progress: BTreeMap<String, Progress>,
}

/// When a check runs next, for the plan it was worked out from.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub at: i64,
    /// "every/daily": a changed interval plans the check again.
    pub plan: String,
    /// The first check after login ran.
    pub first_done: bool,
    /// When it last ran (seconds; 0 never).
    pub last: i64,
}

/// Per Ctrl app: counters for the status, the next background check.
#[derive(Default, Clone)]
pub struct AppRt {
    /// The next check of each kind ("" is the app's main check).
    pub next: BTreeMap<String, Slot>,
    pub last_wake: i64,
    pub last_push_wake: i64,
    pub wakes: u32,
    pub notifications: u32,
    pub resident_started: bool,
    pub lock: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Default)]
pub struct Inner {
    pub handover: bool,
    pub apps: BTreeMap<String, AppReg>,
    pub topics: Vec<Topic>,
    pub progress: BTreeMap<String, Progress>,
    pub progress_dirty: bool,
    pub streams: BTreeMap<String, streams::Handle>,
    pub history: VecDeque<HistoryItem>,
    pub app_rt: HashMap<String, AppRt>,
    pub online: bool,
}

pub struct Shared {
    pub conn: zbus::Connection,
    pub inner: Mutex<Inner>,
    /// Bumped on resume and when the network comes back: every stream reconnects at once.
    pub kick: watch::Sender<u64>,
    /// Wakes the scheduler to look at the check times again.
    pub resched: Notify,
    /// Wakes the reload task (a file in the config folder changed).
    pub reload_req: Notify,
    pub started: i64,
    pub http: reqwest::Client,
}

impl Shared {
    pub async fn start() -> anyhow_lite::Result<Arc<Shared>> {
        let conn = crate::api::serve().await?;
        let http = crate::streams::client()?;
        let (kick, _) = watch::channel(0u64);
        let saved: SavedState = std::fs::read(state_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let inner = Inner { progress: saved.progress, online: true, ..Default::default() };
        let sh = Arc::new(Shared { conn, inner: Mutex::new(inner), kick, resched: Notify::new(), reload_req: Notify::new(), started: common::now(), http });
        crate::api::attach(&sh).await;
        crate::notes::load(&sh);
        Ok(sh)
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut g)
    }

    /// Reads the config folder again and brings the streams, residents and checks in line.
    pub async fn reload(self: &Arc<Self>) {
        let handover = common::handover_file().exists();
        let apps: BTreeMap<String, AppReg> = if handover { common::load_apps().into_iter().filter(|a| a.enabled).map(|a| (a.app_id.clone(), a)).collect() } else { BTreeMap::new() };
        let topics: Vec<Topic> = common::load_topics().topics.into_iter().filter(|t| t.enabled && common::topic_ok(&t.topic) && !t.server.trim().is_empty()).collect();
        let now = common::now();
        self.with(|i| {
            i.handover = handover;
            // A topic seen for the first time starts now: older messages are history, not news.
            let mut keys: Vec<(String, i64)> = vec![];
            for a in apps.values() {
                for s in &a.subscriptions {
                    keys.push((s.key(), now));
                }
            }
            for t in &topics {
                keys.push((t.subscription().key(), if t.added > 0 { t.added.min(now) } else { now }));
            }
            for (k, start) in &keys {
                if !i.progress.contains_key(k) {
                    i.progress.insert(k.clone(), Progress { last_time: *start, ..Default::default() });
                    i.progress_dirty = true;
                }
            }
            // Forget topics nobody listens to any more.
            let before = i.progress.len();
            i.progress.retain(|k, _| keys.iter().any(|(x, _)| x == k));
            if i.progress.len() != before {
                i.progress_dirty = true;
            }
            for id in apps.keys() {
                i.app_rt.entry(id.clone()).or_default();
            }
            i.app_rt.retain(|id, _| apps.contains_key(id));
            i.apps = apps;
            i.topics = topics;
        });
        self.save_progress();
        streams::sync(self);
        self.resched.notify_one();
        crate::apps::start_residents(self).await;
        crate::api::changed(self).await;
        log::debug(&format!("reloaded: handover {handover}, {} apps, {} streams", self.with(|i| i.apps.len()), self.with(|i| i.streams.len())));
    }

    pub fn save_progress(&self) {
        let data = self.with(|i| {
            if !i.progress_dirty {
                return None;
            }
            i.progress_dirty = false;
            serde_json::to_vec(&SavedState { progress: i.progress.clone() }).ok()
        });
        if let Some(d) = data {
            if let Err(e) = common::write_private(&state_file(), &d) {
                log::warn(&format!("can't save the topics' progress: {e}"));
            }
        }
    }

    pub fn save_now(&self) {
        self.with(|i| i.progress_dirty = true);
        self.save_progress();
        crate::notes::save(self);
    }

    /// Whether a message is new for its topic; remembers it when it is.
    pub fn accept(&self, key: &str, id: &str, time: i64) -> bool {
        let ok = self.with(|i| {
            let p = i.progress.entry(key.to_string()).or_default();
            if id.is_empty() || p.recent.iter().any(|r| r == id) || time < p.last_time {
                return false;
            }
            p.recent.push_back(id.to_string());
            while p.recent.len() > RECENT_IDS {
                p.recent.pop_front();
            }
            p.last_time = p.last_time.max(time);
            i.progress_dirty = true;
            true
        });
        if ok {
            self.save_progress();
        }
        ok
    }

    /// A keepalive at `time` on a live stream: everything before it has arrived.
    pub fn caught_up(&self, keys: &[String], time: i64) {
        self.with(|i| {
            for k in keys {
                if let Some(p) = i.progress.get_mut(k) {
                    // A minute's grace: a message stamped just before the keepalive may still be on its way.
                    let f = time - 60;
                    if f > p.floor {
                        p.floor = f;
                        i.progress_dirty = true;
                    }
                }
            }
        });
        // Written lazily: losing a floor only means a slightly older since= after a crash.
    }

    pub fn push_history(&self, item: HistoryItem) {
        self.with(|i| {
            i.history.push_front(item);
            while i.history.len() > HISTORY {
                i.history.pop_back();
            }
        });
    }

    pub fn kick_all(&self, why: &str) {
        log::debug(&format!("reconnecting every stream: {why}"));
        self.kick.send_modify(|g| *g += 1);
    }
}

fn state_file() -> std::path::PathBuf {
    common::state_dir().join(if common::test_mode() { "state-test.json" } else { "state.json" })
}

/// A tiny error type (no anyhow in the daemon).
pub mod anyhow_lite {
    pub type Result<T> = std::result::Result<T, Error>;
    #[derive(Debug)]
    pub struct Error(pub String);
    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl<E: std::error::Error> From<E> for Error {
        fn from(e: E) -> Self {
            Error(e.to_string())
        }
    }
}
