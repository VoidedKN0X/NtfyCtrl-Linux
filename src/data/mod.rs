// SPDX-License-Identifier: GPL-3.0-only
//! What the window keeps: its settings, the app lock, the topics' logins in the keyring, and the
//! settings file for backing up.

pub mod auth;
pub mod away;
pub mod backup;
pub mod fprint;
pub mod guard;
pub mod lock;
#[allow(dead_code)]
pub mod lockstate;
pub(crate) use crate::intact;
pub mod settings;

/// ~/.local/share/ntfyctrl (the app lock's state).
pub fn data_dir() -> std::path::PathBuf {
    gtk::glib::user_data_dir().join("ntfyctrl")
}
