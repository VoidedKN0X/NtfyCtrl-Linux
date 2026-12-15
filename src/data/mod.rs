// SPDX-License-Identifier: GPL-3.0-only
//! What the window keeps: its settings, the app lock, the topics' logins in the keyring, and the
//! settings file for backing up.

pub mod auth;
pub mod backup;
pub mod lock;
pub mod settings;

/// ~/.local/share/ntfyctrl (the app lock's state).
pub fn data_dir() -> std::path::PathBuf {
    gtk::glib::user_data_dir().join("ntfyctrl")
}

/// Writes `bytes` to `path` readable by you only (0600): settings, keys, history and caches stay private.
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    // An older file keeps its mode on open: make it private too.
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    f.write_all(bytes)
}
