// SPDX-License-Identifier: GPL-3.0-only
//! The window's screens.

// The shared Ctrl file: not every app uses all of it (set_radius, set_backdrop).
#[allow(dead_code)]
pub mod blurbar;
pub mod release;
#[cfg(feature = "testhooks")]
pub mod soak;
#[cfg(feature = "testhooks")]
pub mod frametest;
pub mod history;
pub mod home;
pub mod cover;
pub mod calm;
pub mod fit;
pub mod inview;
pub mod room;
pub mod lock;
pub mod unreadable;
pub mod overview;
pub mod settings;
pub mod topics;
pub mod touchtext;
pub mod stays;
pub mod util;
pub mod hint;
pub mod widgets;
pub mod window;
pub mod you;
