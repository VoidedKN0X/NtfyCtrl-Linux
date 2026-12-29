// SPDX-License-Identifier: GPL-3.0-only
//! Overview: whether the service runs and how little it costs, the switch that hands the Ctrl apps
//! over to it, each Ctrl app it serves, and its connections to the ntfy servers.

use adw::prelude::*;
use ntfyctrl_common::{AppReg, AppStatus, Status, StreamStatus};

use crate::daemon;
use crate::i18n::{f, plural, t};
use crate::rt;
use crate::ui::util::{ago, host, mb, when};
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn view(win: &Window) -> gtk::Box {
    let col = column();
    let root = crate::ui::home::tab(win, t("Overview"), &col);
    let (w, c) = (win.clone(), col.clone());
    let refresh = move || {
        let (w, c) = (w.clone(), c.clone());
        rt::spawn_local(async move {
            let st = daemon::status().await;
            clear(&c);
            build(&w, &c, st);
        });
    };
    refresh();
    let r = refresh.clone();
    daemon::on_changed(&col, move || r());
    let r = refresh.clone();
    crate::events::on(crate::events::Event::Settings, &col, move |_| r());
    root
}

fn state_label(s: &str) -> (&'static str, &'static str) {
    match s {
        "connected" => (t("Connected"), "on"),
        "connecting" => (t("Connecting…"), "warn"),
        "waiting" => (t("Waiting for the network"), "warn"),
        "failed" => (t("Refused by the server"), "off"),
        _ => (t("Off"), ""),
    }
}

fn chip(text: &str, class: Option<&str>) -> gtk::Label {
    let l = gtk::Label::builder().label(text).css_classes(["chip"]).valign(gtk::Align::Center).build();
    if let Some(c) = class {
        l.add_css_class(c);
    }
    l
}

fn stat(value: &str, label: &str) -> gtk::Box {
    let b = vbox(2);
    b.add_css_class("stat-tile");
    b.set_hexpand(true);
    b.append(&gtk::Label::builder().label(value).xalign(0.0).css_classes(["stat-value"]).build());
    b.append(&gtk::Label::builder().label(label.to_uppercase()).xalign(0.0).wrap(true).css_classes(["stat-label"]).build());
    b
}

fn hero(win: &Window, col: &gtk::Box, st: &Option<Status>) {
    let card = vbox(10);
    card.add_css_class("ctrl-card");
    let row = hbox(10);
    let dot = gtk::Box::builder().css_classes(["state-dot", if st.is_some() { "on" } else { "off" }]).valign(gtk::Align::Center).build();
    row.append(&dot);
    let title = if st.is_some() { t("NtfyCtrl is listening") } else { t("NtfyCtrl's service isn't running") };
    row.append(&gtk::Label::builder().label(title).xalign(0.0).wrap(true).hexpand(true).css_classes(["title-3"]).build());
    card.append(&row);
    match st {
        Some(s) => {
            let line = f("ntfyctrld {version} · since {time}", &[("version", &s.version), ("time", &when(s.started))]);
            card.append(&label(&line, &["mono", "dim-label"]));
            // The numbers go on a second line when they don't fit beside each other: at the largest text
            // size the row was wider than the screen, and every page of the app with it.
            let tiles = adw::WrapBox::builder().child_spacing(10).line_spacing(10).justify(adw::JustifyMode::Fill).justify_last_line(true).build();
            let connected = s.streams.iter().filter(|x| x.state == "connected").count();
            tiles.append(&stat(&format!("{connected}/{}", s.streams.len()), t("Connections")));
            tiles.append(&stat(&mb(s.rss_kb), t("Memory")));
            tiles.append(&stat(&s.apps.len().to_string(), t("Ctrl apps")));
            card.append(&tiles);
        }
        None => {
            card.append(&label(t("Without it, no topic is listened to and the Ctrl apps handed over to NtfyCtrl get no pushes or background checks."), &["dim-label"]));
            if daemon::installed() {
                let w = win.clone();
                card.append(&wide_button("media-playback-start-symbolic", t("Start"), true, move || {
                    if !daemon::start() {
                        w.toast(t("Couldn't start the service"));
                    }
                }));
            } else {
                card.append(&label(t("ntfyctrld isn't installed next to NtfyCtrl. Install NtfyCtrl again with its install.sh."), &["error"]));
            }
        }
    }
    col.append(&card);
}

fn app_row(win: &Window, reg: Option<&AppReg>, a: &AppStatus) -> adw::ActionRow {
    let mut parts = vec![];
    if a.topics > 0 {
        parts.push(plural(a.topics as i64, "{n} topic", "{n} topics", &[]));
    }
    if a.check_every_min > 0 {
        parts.push(f("checks every {n} min", &[("n", &a.check_every_min)]));
    }
    if a.next_check > 0 {
        parts.push(f("next at {time}", &[("time", &when(a.next_check))]));
    }
    if a.last_wake > 0 {
        parts.push(f("woken {when}", &[("when", &ago(a.last_wake))]));
    }
    let r = nav_row(&a.name, Some(&parts.join(t(" · "))), Some("ntfyctrl-apps-symbolic"), {
        let (w, a, reg) = (win.clone(), a.clone(), reg.cloned());
        move || app_sheet(&w, &a, reg.as_ref())
    });
    if a.running {
        r.add_suffix(&chip(t("Running"), None));
    }
    if a.resident {
        r.add_suffix(&chip(t("Stays on"), Some("muted")));
    }
    r
}

/// One Ctrl app: what NtfyCtrl does for it, its notification categories (set in the app), and Check now.
fn app_sheet(win: &Window, a: &AppStatus, reg: Option<&AppReg>) {
    let b = vbox(12);
    b.set_margin_start(12);
    b.set_margin_end(12);
    b.set_margin_bottom(16);
    let g = group(None, Some(t("Each Ctrl app keeps its own notification settings; change them in the app. NtfyCtrl only listens and keeps the time for it.")));
    g.add(&row(t("Topics"), Some(&a.topics.to_string()), Some("ntfyctrl-bell-symbolic")));
    let checks = if a.check_every_min > 0 { f("Every {n} minutes", &[("n", &a.check_every_min)]) } else { t("None").to_string() };
    g.add(&row(t("Background checks"), Some(&checks), Some("alarm-symbolic")));
    g.add(&row(t("Woken"), Some(&f("{n} times, last {when}", &[("n", &a.wakes), ("when", &if a.last_wake > 0 { ago(a.last_wake) } else { t("never").to_string() })])), Some("ntfyctrl-stream-symbolic")));
    g.add(&row(t("Notifications posted for it"), Some(&a.notifications.to_string()), Some("ntfyctrl-history-symbolic")));
    if a.resident {
        g.add(&row(t("Stays on in the background"), Some(t("Something only the app itself can do needs it running (an open connection, a timer, a progress notification). NtfyCtrl starts it at login.")), Some("utilities-system-monitor-symbolic")));
    }
    b.append(&g);
    if let Some(r) = reg.filter(|r| !r.categories.is_empty()) {
        let g = group(Some(t("Notifies about")), None);
        for c in &r.categories {
            let rr = row(&c.label, None, None);
            rr.add_suffix(&chip(if c.on { t("On") } else { t("Off") }, if c.on { None } else { Some("muted") }));
            g.add(&rr);
        }
        b.append(&g);
    }
    let d = sheet(win.widget(), &a.name, &b);
    let (w, id, d2) = (win.clone(), a.app_id.clone(), d.clone());
    b.append(&wide_button("view-refresh-symbolic", t("Check now"), true, move || {
        let (w, id, d2) = (w.clone(), id.clone(), d2.clone());
        rt::spawn_local(async move {
            let ok = daemon::check_now(&id).await;
            w.toast(if ok { t("Checking…") } else { t("The service isn't running") });
            d2.close();
        });
    }));
}

fn stream_row(s: &StreamStatus) -> adw::ActionRow {
    let (state, class) = state_label(&s.state);
    let mut sub = vec![plural(s.topics.len() as i64, "{n} topic", "{n} topics", &[])];
    if s.last_message > 0 {
        sub.push(f("last message {when}", &[("when", &ago(s.last_message))]));
    }
    if s.reconnects > 0 {
        sub.push(plural(s.reconnects as i64, "{n} reconnect", "{n} reconnects", &[]));
    }
    if !s.error.is_empty() && s.state != "connected" {
        sub.push(s.error.clone());
    }
    let r = row(&host(&s.server), Some(&sub.join(t(" · "))), Some("network-server-symbolic"));
    r.add_suffix(&chip(state, if class == "on" { None } else if class == "warn" { Some("warn") } else { Some("muted") }));
    r
}

fn build(win: &Window, col: &gtk::Box, st: Option<Status>) {
    hero(win, col, &st);

    let regs = ntfyctrl_common::load_apps();
    let g = group(Some(t("Ctrl apps")), Some(t("When this is on, each Ctrl app with notifications hands its ntfy topic and background checks to NtfyCtrl the next time it starts, and stops running in the background by itself. Their notifications look exactly as before. Off: every app listens and checks by itself again.")));
    let w = win.clone();
    g.add(&switch_row(t("Take over the Ctrl apps' notifications"), None, Some("ntfyctrl-apps-symbolic"), daemon::handover(), move |on| {
        if !daemon::set_handover(on) {
            w.toast(t("Couldn't change it"));
        }
        crate::events::emit(&crate::events::Event::Settings);
    }));
    match &st {
        Some(s) if !s.apps.is_empty() => {
            for a in &s.apps {
                g.add(&app_row(win, regs.iter().find(|r| r.app_id == a.app_id), a));
            }
        }
        _ if daemon::handover() => g.add(&row(t("No Ctrl app has handed over yet"), Some(t("A Ctrl app hands over the next time it starts with its notifications on.")), None)),
        _ => {}
    }
    col.append(&g);

    if let Some(s) = &st {
        if !s.streams.is_empty() {
            let g = group(Some(t("Connections")), Some(t("One connection per ntfy server, whatever the number of topics. After a network change or a resume NtfyCtrl reconnects at once and asks for what it missed, so nothing is lost or shown twice.")));
            for x in &s.streams {
                g.add(&stream_row(x));
            }
            col.append(&g);
        }
    }

    let g = group(Some(t("Service")), None);
    let w = win.clone();
    let login = switch_row(t("Run in the background"), Some(t("NtfyCtrl's small service delivers the notifications while the apps are closed and starts at login (a systemd user service). Off: it's stopped, and the Ctrl apps handle their own notifications again.")), Some("system-run-symbolic"), daemon::starts_at_login(), move |on| {
        if !daemon::set_starts_at_login(on) {
            w.toast(t("Couldn't change it"));
        }
    });
    login.set_sensitive(!crate::test_mode());
    g.add(&login);
    col.append(&g);
}
