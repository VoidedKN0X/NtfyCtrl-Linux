// SPDX-License-Identifier: GPL-3.0-only
//! Where a message goes: to the Ctrl app whose topic it is (the app's own code decides what to
//! notify, exactly as when it listened itself), and for the topics you added in NtfyCtrl, a
//! notification made here the way the ntfy app makes one: title, message, tags as emoji, priority
//! as urgency, the click link as the tap, and the message's view/http actions as buttons.

use std::sync::Arc;

use ntfyctrl_common::HistoryItem;
use serde_json::Value;

use crate::core::Shared;
use crate::notes::{Action, Spec};
use crate::streams::{s, text};

pub async fn dispatch(sh: &Arc<Shared>, key: &str, topic: &str, v: Value) {
    let (apps, own) = sh.with(|i| {
        let apps: Vec<String> = i.apps.values().filter(|a| a.subscriptions.iter().any(|x| x.key() == key)).map(|a| a.app_id.clone()).collect();
        let own: Vec<_> = i.topics.iter().filter(|t| t.subscription().key() == key).cloned().collect();
        (apps, own)
    });
    let priority = v.get("priority").and_then(|p| p.as_u64()).unwrap_or(3).clamp(1, 5) as u8;
    let tags: Vec<String> = v.get("tags").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).take(10).map(|x| x.chars().take(40).collect()).collect()).unwrap_or_default();
    let mut item = HistoryItem {
        id: s(&v, "id", 64),
        time: v.get("time").and_then(|t| t.as_i64()).unwrap_or(0),
        key: key.to_string(),
        topic: topic.to_string(),
        app_id: apps.first().cloned().unwrap_or_default(),
        title: s(&v, "title", 200),
        // As long as ntfy lets a message be by default (the owner of a server can allow more).
        message: text(&v, "message", 4096),
        priority,
        tags: tags.clone(),
        click: s(&v, "click", 500),
        outcome: String::new(),
    };
    for app in &apps {
        // At most one wake-up per push gap, as the app's own stream allowed.
        let now = ntfyctrl_common::now();
        let allowed = sh.with(|i| {
            let gap = i.apps.get(app).map(|a| a.push_min_gap_s as i64).unwrap_or(0);
            let Some(r) = i.app_rt.get_mut(app) else { return false };
            if gap > 0 && r.last_push_wake > 0 && now >= r.last_push_wake && now - r.last_push_wake < gap {
                return false;
            }
            r.last_push_wake = now;
            true
        });
        if !allowed {
            item.outcome = "throttled".into();
            continue;
        }
        item.outcome = "woke".into();
        let payload = serde_json::json!({ "trigger": "push", "message": v }).to_string();
        crate::apps::wake(sh, app, payload);
    }
    for t in own {
        if t.muted {
            item.outcome = "muted".into();
        } else if priority < t.min_priority {
            item.outcome = "filtered".into();
        } else {
            item.outcome = "notified".into();
            let spec = spec_for(&t, &v, priority, &tags);
            crate::notes::post_own(sh, spec).await;
        }
    }
    sh.push_history(item);
    crate::api::changed(sh).await;
}

/// ntfy's emoji short codes (the ones people use in scripts and alerts).
fn emoji(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "+1" | "thumbsup" => "👍",
        "-1" | "thumbsdown" => "👎",
        "warning" => "⚠️",
        "rotating_light" => "🚨",
        "white_check_mark" => "✅",
        "heavy_check_mark" => "✔️",
        "x" => "❌",
        "no_entry" => "⛔",
        "no_entry_sign" => "🚫",
        "tada" => "🎉",
        "partying_face" => "🥳",
        "skull" => "💀",
        "fire" => "🔥",
        "bell" => "🔔",
        "loudspeaker" => "📢",
        "computer" => "💻",
        "floppy_disk" => "💾",
        "cd" => "💿",
        "package" => "📦",
        "lock" => "🔒",
        "unlock" => "🔓",
        "key" => "🔑",
        "zap" => "⚡",
        "bulb" => "💡",
        "battery" => "🔋",
        "electric_plug" => "🔌",
        "hourglass" => "⌛",
        "stopwatch" => "⏱️",
        "calendar" => "📅",
        "email" | "envelope" => "✉️",
        "mailbox" => "📫",
        "house" => "🏠",
        "door" => "🚪",
        "camera" => "📷",
        "movie_camera" => "🎥",
        "tv" => "📺",
        "film_strip" => "🎞️",
        "musical_note" => "🎵",
        "printer" => "🖨️",
        "satellite" => "📡",
        "globe_with_meridians" => "🌐",
        "cloud" => "☁️",
        "sunny" => "☀️",
        "snowflake" => "❄️",
        "thermometer" => "🌡️",
        "droplet" => "💧",
        "chart_with_upwards_trend" => "📈",
        "chart_with_downwards_trend" => "📉",
        "information_source" => "ℹ️",
        "question" => "❓",
        "exclamation" => "❗",
        "heart" => "❤️",
        "star" => "⭐",
        "robot" => "🤖",
        "ghost" => "👻",
        "dog" => "🐶",
        "cat" => "🐱",
        "rocket" => "🚀",
        "wrench" => "🔧",
        "hammer" => "🔨",
        "gear" => "⚙️",
        "shield" => "🛡️",
        "mag" => "🔍",
        "triangular_flag_on_post" => "🚩",
        "checkered_flag" => "🏁",
        "red_circle" => "🔴",
        "green_circle" => "🟢",
        "yellow_circle" => "🟡",
        "large_blue_circle" | "blue_circle" => "🔵",
        "arrow_up" => "⬆️",
        "arrow_down" => "⬇️",
        "construction" => "🚧",
        "money_with_wings" => "💸",
        "moneybag" => "💰",
        "shopping_cart" => "🛒",
        "truck" => "🚚",
        "car" => "🚗",
        "bike" => "🚲",
        "pill" => "💊",
        "syringe" => "💉",
        "earth_africa" | "earth_americas" | "earth_asia" => "🌍",
        _ => return None,
    })
}

/// The notification for a message on one of your own topics, as the ntfy app shows it: emoji tags
/// before the title, other tags under the message.
pub fn spec_for(t: &ntfyctrl_common::Topic, v: &Value, priority: u8, tags: &[String]) -> Spec {
    let emojis: String = tags.iter().filter_map(|x| emoji(x)).collect::<Vec<_>>().join(" ");
    let others: Vec<&String> = tags.iter().filter(|x| emoji(x).is_none()).collect();
    let title = s(v, "title", 250);
    let mut summary = if title.is_empty() { t.title().to_string() } else { title };
    if !emojis.is_empty() {
        summary = format!("{emojis} {summary}");
    }
    let mut body = text(v, "message", 2000);
    let attach = v.get("attachment").map(|a| s(a, "name", 120)).unwrap_or_default();
    if body.is_empty() && !attach.is_empty() {
        body = attach.clone();
    }
    if !others.is_empty() {
        let line = format!("Tags: {}", others.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", "));
        body = if body.is_empty() { line } else { format!("{body}\n{line}") };
    }
    let click = s(v, "click", 2000);
    let mut actions = vec![];
    if let Some(list) = v.get("actions").and_then(|a| a.as_array()) {
        for a in list.iter().take(3) {
            let label = s(a, "label", 40);
            let url = s(a, "url", 2000);
            if label.is_empty() || url.is_empty() {
                continue;
            }
            match a.get("action").and_then(|x| x.as_str()) {
                Some("view") => actions.push((label, Action::OpenUrl(url))),
                Some("http") => {
                    let method = a.get("method").and_then(|m| m.as_str()).unwrap_or("POST").to_uppercase();
                    let headers: Vec<(String, String)> = a.get("headers").and_then(|h| h.as_object()).map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).take(10).collect()).unwrap_or_default();
                    actions.push((label, Action::Http { method, url, headers, body: s(a, "body", 8000) }));
                }
                _ => {}
            }
        }
    }
    Spec {
        tag: format!("own:{}:{}", t.id, s(v, "id", 64)),
        summary,
        body,
        urgency: match priority {
            1 | 2 => 0,
            5 => 2,
            _ => 1,
        },
        category: (priority >= 4).then(|| "im.received".to_string()),
        default: if click.is_empty() { Action::OpenTopic(t.id.clone()) } else { Action::OpenUrl(click) },
        buttons: actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_ntfy() {
        let t = ntfyctrl_common::Topic { id: "t1".into(), topic: "alerts".into(), display_name: "Backups".into(), ..Default::default() };
        let v: Value = serde_json::from_str(r#"{"id":"abc","time":1,"event":"message","topic":"alerts","message":"Disk full","title":"NAS","tags":["warning","nas"],"priority":5,"click":"https://example.org","actions":[{"action":"view","label":"Open","url":"https://example.org/x"},{"action":"http","label":"Ack","url":"https://example.org/ack","method":"put"}]}"#).unwrap();
        let tags = vec!["warning".to_string(), "nas".to_string()];
        let sp = spec_for(&t, &v, 5, &tags);
        assert_eq!(sp.summary, "⚠️ NAS");
        assert_eq!(sp.body, "Disk full\nTags: nas");
        assert_eq!(sp.urgency, 2);
        assert_eq!(sp.buttons.len(), 2);
        let v2: Value = serde_json::from_str(r#"{"id":"b","message":"hi"}"#).unwrap();
        let sp2 = spec_for(&t, &v2, 2, &[]);
        assert_eq!(sp2.summary, "Backups");
        assert_eq!(sp2.urgency, 0);
        assert!(matches!(sp2.default, Action::OpenTopic(_)));
    }

    /// Messages with fields of the wrong type, missing, huge or very long: a notification is still
    /// made (or nothing), never a panic.
    #[test]
    fn hostile_messages_never_panic() {
        let t = ntfyctrl_common::Topic { id: "t1".into(), topic: "alerts".into(), ..Default::default() };
        let long = "ﺍﻟ🌧️".repeat(5000);
        let vals = [Value::Null, Value::from(""), Value::from(long.clone()), Value::from(-1), Value::from(i64::MAX), Value::from(1e300), serde_json::json!([]), serde_json::json!({}), serde_json::json!([null, 1, "x"]), serde_json::json!([{"action": 5, "label": null, "url": "javascript:x"}]), serde_json::json!([{"action": "http", "label": long, "url": "ftp://x", "method": 7, "headers": 1, "body": []}])];
        for k in ["title", "message", "click", "actions", "tags", "priority", "attachment", "icon", "time", "id"] {
            for v in &vals {
                let mut m = serde_json::json!({"id": "a", "event": "message", "topic": "alerts", "message": "x"});
                m[k] = v.clone();
                // As the caller passes them: at most 10 tags of 40 characters.
                let tags: Vec<String> = vec![long.chars().take(40).collect(), "warning".into(), String::new()];
                let sp = spec_for(&t, &m, 7, &tags);
                assert!(sp.summary.chars().count() <= 6000 && sp.body.chars().count() <= 6000, "{k}");
            }
        }
    }
}
