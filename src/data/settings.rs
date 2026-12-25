// SPDX-License-Identifier: GPL-3.0-only
//! The window's own settings (~/.config/ntfyctrl/settings.json): the look and when the app lock
//! asks again. The service has no settings of its own beyond your topics.

use crate::intact::{self, State};
use serde::{Deserialize, Serialize};

/// Seconds away before the lock asks again; -1 only when the app restarts.
pub const LOCK_TIMEOUTS: [i64; 6] = [0, 60, 300, 900, 3600, -1];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "light", "dark" or "black".
    pub theme: String,
    pub wallpaper_colour: bool,
    pub reduce_transparency: bool,
    pub lock_timeout: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: "system".into(), wallpaper_colour: true, reduce_transparency: false, lock_timeout: 0 }
    }
}

pub fn load() -> Settings {
    let (s, state) = intact::load_checked::<Settings>(&ntfyctrl_common::settings_file());
    if state == State::Damaged {
        // (A copy of the file as it was is kept, intact.rs.)
        save(&s);
    }
    s
}

pub fn save(s: &Settings) {
    let _ = intact::write(&ntfyctrl_common::settings_file(), &serde_json::to_vec_pretty(s).unwrap_or_default());
}

pub fn update(f: impl FnOnce(&mut Settings)) -> Settings {
    let mut s = load();
    f(&mut s);
    save(&s);
    crate::events::emit(&crate::events::Event::Settings);
    s
}
