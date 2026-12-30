// SPDX-License-Identifier: GPL-3.0-only
//! History: the latest messages on every topic and what NtfyCtrl did with each (notified, woke a
//! Ctrl app, muted, filtered). Kept by the service in memory only, never written to disk.

use std::cell::RefCell;

use adw::prelude::*;
use ntfyctrl_common::{self as common, HistoryItem};

use crate::daemon;
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::util::{masked, when};
use crate::ui::widgets::*;
use crate::ui::window::Window;

thread_local! {
    /// Only this topic's messages (a tapped notification), or all.
    static FILTER: RefCell<Option<String>> = const { RefCell::new(None) };
    static REFRESH: RefCell<Option<std::rc::Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Shows only one of your topics' messages.
pub fn show_topic(id: &str) {
    FILTER.with(|f| f.replace(Some(id.to_string())));
    if let Some(r) = REFRESH.with(|r| r.borrow().clone()) {
        r();
    }
}

pub fn view(win: &Window) -> gtk::Box {
    let col = column();
    let root = crate::ui::home::tab(win, t("History"), &col);
    let (w, c) = (win.clone(), col.clone());
    let refresh: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
        let (w, c) = (w.clone(), c.clone());
        rt::spawn_local(async move {
            let items = daemon::history(ntfyctrl_common_history_max()).await;
            let running = daemon::status().await.is_some();
            clear(&c);
            build(&w, &c, items, running);
        });
    });
    refresh();
    REFRESH.with(|r| r.replace(Some(refresh.clone())));
    let r = refresh.clone();
    daemon::on_changed(&col, move || r());
    root
}

fn ntfyctrl_common_history_max() -> u32 {
    200
}

fn outcome_text(i: &HistoryItem, app: &str) -> String {
    match i.outcome.as_str() {
        "woke" => f("Woke {app}", &[("app", &app)]),
        "throttled" => f("{app} was woken less than a minute ago", &[("app", &app)]),
        "muted" => t("Muted").to_string(),
        "filtered" => t("Below the priority you chose").to_string(),
        _ => t("Notified").to_string(),
    }
}

/// A chip with a name of any length: it ends in "…" (the whole name is its tooltip). One long name without a space made
/// every page of the app wider than the screen.
fn name_chip(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(text).tooltip_text(text).ellipsize(gtk::pango::EllipsizeMode::End).valign(gtk::Align::Center).css_classes(classes.iter().map(|c| c.to_string()).collect::<Vec<_>>()).build()
}

fn build(win: &Window, col: &gtk::Box, items: Vec<HistoryItem>, running: bool) {
    let topics = common::load_topics().topics;
    let apps = common::load_apps();
    let filter = FILTER.with(|f| f.borrow().clone());
    let filter_topic = filter.as_ref().and_then(|id| topics.iter().find(|x| &x.id == id).cloned());
    if let Some(ft) = &filter_topic {
        let bar = hbox(8);
        bar.append(&name_chip(&f("Only {topic}", &[("topic", &ft.title())]), &["chip"]));
        let all = gtk::Button::builder().label(t("Show all")).css_classes(["flat"]).build();
        all.connect_clicked(|_| {
            FILTER.with(|f| f.replace(None));
            if let Some(r) = REFRESH.with(|r| r.borrow().clone()) {
                r();
            }
        });
        bar.append(&all);
        col.append(&bar);
    }
    let key_of = |tp: &ntfyctrl_common::Topic| tp.subscription().key();
    let shown: Vec<&HistoryItem> = items.iter().filter(|i| filter_topic.as_ref().is_none_or(|ft| i.key == key_of(ft))).collect();
    if shown.is_empty() {
        let body = if running { t("Messages on your topics and the Ctrl apps' topics show up here as they arrive.") } else { t("NtfyCtrl's service isn't running.") };
        col.append(&message_view("ntfyctrl-history-symbolic", t("No messages yet"), Some(body), None));
        return;
    }
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    let mut opens = Vec::new();
    for i in shown {
        let own = topics.iter().find(|tp| key_of(tp) == i.key);
        let app = apps.iter().find(|a| a.app_id == i.app_id).map(|a| a.name.clone()).unwrap_or_else(|| i.app_id.rsplit('.').next().unwrap_or("").to_string());
        let source = match own {
            Some(tp) => tp.title().to_string(),
            None if !i.app_id.is_empty() => format!("{app} · {}", masked(&i.topic)),
            None => masked(&i.topic),
        };
        let b = vbox(4);
        b.add_css_class("history-row");
        let head = hbox(8);
        let title = if !i.title.is_empty() { i.title.clone() } else { source.clone() };
        let title = gtk::Label::builder().label(&title).xalign(0.0).hexpand(true).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["history-title"]).build();
        let time = gtk::Label::builder().label(when(i.time)).xalign(0.0).css_classes(["history-time"]).build();
        head.append(&title);
        head.append(&time);
        // (Large text: the time goes under the title.)
        let (tl, tm) = (title.downgrade(), time.downgrade());
        crate::ui::fit::when_sized(&head, move |head, width| {
            let (Some(tl), Some(tm)) = (tl.upgrade(), tm.upgrade()) else { return };
            let wide = |l: &gtk::Label| l.measure(gtk::Orientation::Horizontal, -1).1;
            let below = wide(&tm) * 5 > width && wide(&tl) + wide(&tm) + 8 > width - 64;
            head.set_orientation(if below { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal });
            head.set_spacing(if below { 0 } else { 8 });
        });
        b.append(&head);
        // (On one line: "three lines" counts for each line of its own.)
        // A Ctrl app's message is a wake-up for it (often a webhook's JSON); the app shows what matters.
        let text = if i.app_id.is_empty() { i.message.split_whitespace().collect::<Vec<_>>().join(" ") } else { String::new() };
        if !text.is_empty() {
            b.append(&gtk::Label::builder().label(&text).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["dim-label"]).build());
        }
        let chips = hbox(6);
        if !i.title.is_empty() {
            chips.append(&name_chip(&source, &["chip", "muted"]));
        }
        chips.append(&gtk::Label::builder().label(outcome_text(i, &app)).css_classes(if i.outcome == "notified" || i.outcome == "woke" { vec!["chip"] } else { vec!["chip", "muted"] }).build());
        b.append(&chips);
        let r = gtk::ListBoxRow::builder().child(&b).activatable(true).build();
        let (w, it, src) = (win.clone(), i.clone(), source.clone());
        opens.push(Box::new(move || detail(&w, &it, &src)) as Box<dyn Fn()>);
        list.append(&r);
    }
    // (A tap only comes as the list's signal, and the row's own one leads back to it.)
    list.connect_row_activated(move |_, r| {
        if let Some(open) = opens.get(r.index().max(0) as usize) {
            open();
        }
    });
    col.append(&list);
    col.append(&label(t("Kept in memory only, never on disk: the latest 200 messages, until NtfyCtrl's service restarts."), &["field-note"]));
    let w = win.clone();
    col.append(&wide_button("edit-clear-all-symbolic", t("Clear history"), false, move || {
        let w2 = w.clone();
        confirm(w.widget(), t("Clear the history?"), t("The messages are removed from NtfyCtrl. Notifications already shown stay."), t("Clear"), true, move || {
            let _ = &w2;
            rt::spawn_local(async move {
                daemon::clear_history().await;
            });
        });
    }));
}

/// One message in full.
fn detail(win: &Window, i: &HistoryItem, source: &str) {
    let b = vbox(12);
    b.set_margin_start(16);
    b.set_margin_end(16);
    b.set_margin_bottom(18);
    if !i.title.is_empty() {
        b.append(&label(&i.title, &["title-3"]));
    }
    if i.app_id.is_empty() && !i.message.is_empty() {
        let m = label(&i.message, &["message-text"]);
        m.set_selectable(true);
        b.append(&m);
    }
    let g = group(None, None);
    g.add(&row(t("Topic"), Some(source), Some("ntfyctrl-bell-symbolic")));
    g.add(&row(t("Received"), Some(&when(i.time)), Some("ntfyctrl-history-symbolic")));
    g.add(&row(t("Priority"), Some(&i.priority.to_string()), Some("funnel-symbolic")));
    if !i.tags.is_empty() {
        g.add(&row(t("Tags"), Some(&i.tags.join(", ")), Some("tag-symbolic")));
    }
    b.append(&g);
    if i.app_id.is_empty() && (i.click.starts_with("https://") || i.click.starts_with("http://")) {
        let (w, url) = (win.clone(), i.click.clone());
        b.append(&wide_button("web-browser-symbolic", t("Open link"), true, move || open_uri(w.widget(), &url)));
    }
    let d = sheet(win.widget(), t("Message"), &b);
    // The page takes the focus, not the message: a long one would come into sight by its end.
    if let Some(sc) = b.ancestor(gtk::ScrolledWindow::static_type()) {
        sc.set_focusable(true);
        d.set_focus(Some(&sc));
    }
}
