// SPDX-License-Identifier: GPL-3.0-only
//! Plain lines on stderr (the journal under systemd). NTFYCTRL_LOG=debug for more. Never a topic
//! name, a server address or a message text: they can be secrets.

use std::sync::OnceLock;

fn debug_on() -> bool {
    static D: OnceLock<bool> = OnceLock::new();
    *D.get_or_init(|| std::env::var("NTFYCTRL_LOG").map(|v| v.contains("debug")).unwrap_or(false))
}

pub fn info(s: &str) {
    eprintln!("ntfyctrld: {s}");
}

pub fn warn(s: &str) {
    eprintln!("ntfyctrld: warning: {s}");
}

pub fn debug(s: &str) {
    if debug_on() {
        eprintln!("ntfyctrld: debug: {s}");
    }
}

/// "https://ntfy.example.org" → "https://ntf…" for logs: enough to tell streams apart.
pub fn short(s: &str) -> String {
    let (scheme, rest) = s.split_once("://").unwrap_or(("", s));
    let head: String = rest.chars().take(3).collect();
    format!("{scheme}://{head}…")
}
