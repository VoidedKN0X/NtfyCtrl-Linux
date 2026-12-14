// SPDX-License-Identifier: GPL-3.0-only
//! Times, sizes and hidden topic names, as the window shows them, in the app's language.

use gtk::glib;

use crate::i18n::{f, lang, t};

pub fn month(m: u32) -> &'static str {
    let i = (m.clamp(1, 12) - 1) as usize;
    match lang() {
        "nl" => ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec"][i],
        "fr" => ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."][i],
        "de" => ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."][i],
        _ => ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][i],
    }
}

/// "18:41" today, "14 Dec 18:41" on another day; "" for 0.
pub fn when(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let Ok(d) = glib::DateTime::from_unix_local(ts) else { return String::new() };
    let now = glib::DateTime::now_local().ok();
    let hm = format!("{:02}:{:02}", d.hour(), d.minute());
    let today = now.is_some_and(|n| n.year() == d.year() && n.day_of_year() == d.day_of_year());
    if today { hm } else { format!("{} {} {hm}", d.day_of_month(), month(d.month() as u32)) }
}

/// "3 min", "2 h", "4 d"
pub fn ago(ts: i64) -> String {
    let s = (ntfyctrl_common::now() - ts).max(0);
    if s < 60 {
        t("just now").to_string()
    } else if s < 3600 {
        f("{n} min ago", &[("n", &(s / 60))])
    } else if s < 86_400 {
        f("{n} h ago", &[("n", &(s / 3600))])
    } else {
        f("{n} d ago", &[("n", &(s / 86_400))])
    }
}

/// "3.8 MB"
pub fn mb(kb: u64) -> String {
    format!("{:.1} MB", kb as f64 / 1024.0)
}

/// The host of a server address ("https://ntfy.example.org/x" → "ntfy.example.org").
pub fn host(server: &str) -> String {
    let rest = server.split_once("://").map(|x| x.1).unwrap_or(server);
    rest.split('/').next().unwrap_or(rest).to_string()
}

/// A Ctrl app's topic is a secret (anyone who knows it can post): only its start and end show.
pub fn masked(topic: &str) -> String {
    let c: Vec<char> = topic.chars().collect();
    if c.len() <= 8 {
        return "••••••".into();
    }
    format!("{}••••••{}", c[..2].iter().collect::<String>(), c[c.len() - 4..].iter().collect::<String>())
}

pub fn today_iso() -> String {
    glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d").ok()).map(|s| s.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_and_hosts() {
        assert_eq!(masked("upAbCdEfGh1234"), "up••••••1234");
        assert_eq!(masked("short"), "••••••");
        assert_eq!(host("https://ntfy.example.org/base"), "ntfy.example.org");
        assert_eq!(mb(3824), "3.7 MB");
    }
}
