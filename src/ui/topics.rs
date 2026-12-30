// SPDX-License-Identifier: GPL-3.0-only
//! Topics: the ones you add yourself (any ntfy topic: alerts from scripts, servers, other apps),
//! with an optional login sealed in the keyring, a priority filter and mute; and the Ctrl apps'
//! topics, shown only, as each app manages its own.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use ntfyctrl_common::{self as common, Topic};

use crate::data::auth::{self, Login};
use crate::events::{self, Event};
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::util::{host, masked};
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// A random id for a new topic (also its login's keyring attribute).
pub fn new_id() -> String {
    use rand::Rng;
    let mut r = rand::thread_rng();
    (0..12).map(|_| format!("{:x}", r.gen_range(0..16))).collect()
}

/// A new unguessable topic name, like ntfy's own.
fn random_topic() -> String {
    use rand::Rng;
    let chars: Vec<char> = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".chars().collect();
    let mut r = rand::thread_rng();
    format!("ntfyctrl{}", (0..16).map(|_| chars[r.gen_range(0..chars.len())]).collect::<String>())
}

pub fn priority_label(p: u8) -> &'static str {
    match p {
        0 | 1 => t("All messages"),
        2 => t("Low priority and above"),
        3 => t("Default priority and above"),
        4 => t("High priority and above"),
        _ => t("Urgent only"),
    }
}

pub fn view(win: &Window) -> gtk::Box {
    let col = column();
    let root = crate::ui::home::tab(win, t("Topics"), &col);
    build(win, &col);
    let (w, c) = (win.clone(), col.clone());
    events::on(Event::Topics, &col, move |_| {
        clear(&c);
        build(&w, &c);
    });
    let (w, c) = (win.clone(), col.clone());
    crate::daemon::on_changed(&col, move || {
        clear(&c);
        build(&w, &c);
    });
    root
}

fn build(win: &Window, col: &gtk::Box) {
    let mine = common::load_topics();
    let g = group(Some(t("Your topics")), Some(t("Any ntfy topic on any server: alerts from scripts, backups, servers or other apps. Notifications show as NtfyCtrl's, like the ntfy app shows them.")));
    if mine.topics.is_empty() {
        g.add(&row(t("No topics yet"), Some(t("Add one to get its messages as notifications")), Some("ntfyctrl-bell-symbolic")));
    }
    for tp in &mine.topics {
        let mut sub = vec![format!("{}/{}", host(&tp.server), tp.topic)];
        if tp.min_priority > 1 {
            sub.push(priority_label(tp.min_priority).to_string());
        }
        let (w, id) = (win.clone(), tp.id.clone());
        let r = nav_row(tp.title(), Some(&sub.join(t(" · "))), Some(if tp.muted { "notifications-disabled-symbolic" } else { "ntfyctrl-bell-symbolic" }), move || edit(&w, Some(&id)));
        if !tp.enabled {
            r.add_suffix(&gtk::Label::builder().label(t("Paused")).css_classes(["chip", "muted"]).valign(gtk::Align::Center).build());
        } else if tp.muted {
            r.add_suffix(&gtk::Label::builder().label(t("Muted")).css_classes(["chip", "muted"]).valign(gtk::Align::Center).build());
        }
        if tp.has_auth {
            r.add_suffix(&gtk::Image::from_icon_name("dialog-password-symbolic"));
        }
        g.add(&r);
    }
    col.append(&g);
    let w = win.clone();
    col.append(&wide_button("list-add-symbolic", t("Add a topic"), true, move || edit(&w, None)));

    let apps = if crate::daemon::handover() { common::load_apps() } else { vec![] };
    let subs: Vec<(String, String, String)> = apps.iter().flat_map(|a| a.subscriptions.iter().map(move |s| (a.name.clone(), s.server.clone(), s.topic.clone()))).collect();
    if !subs.is_empty() {
        let g = group(Some(t("From Ctrl apps")), Some(t("Each app sets up its own topic in its notification settings; a message there wakes the app, which then checks and notifies as always. Topic names are partly hidden: anyone who knows one can post to it.")));
        for (name, server, topic) in subs {
            g.add(&row(&name, Some(&format!("{}/{}", host(&server), masked(&topic))), Some("ntfyctrl-apps-symbolic")));
        }
        col.append(&g);
    }
}

fn save_topics(list: common::Topics) -> bool {
    let ok = common::save_topics(&list).is_ok();
    crate::daemon::reload();
    events::emit(&Event::Topics);
    ok
}

/// The page's form can't be used while this lives: a second tap while the keyring is slow would save or remove twice.
struct Busy(gtk::Box);
impl Busy {
    fn new(form: &gtk::Box) -> Busy {
        form.set_sensitive(false);
        Busy(form.clone())
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        self.0.set_sensitive(true);
    }
}

/// The keyring, before a login goes: without an answer nothing changes, or the login would stay in it unseen.
async fn reach_keyring(w: &Window, topic_id: &str) -> bool {
    if crate::data::guard::full() {
        w.toast(t("This couldn't be saved. Is this phone's storage full?"));
        return false;
    }
    let there = rt::run(auth::reachable(topic_id.to_string())).await;
    if !there {
        w.toast(t("This phone's keyring didn't answer, so the login couldn't be removed. Try again."));
    }
    there
}

/// The add or edit page.
pub fn edit(win: &Window, id: Option<&str>) {
    let existing = id.and_then(|id| common::load_topics().topics.into_iter().find(|x| x.id == id));
    let is_new = existing.is_none();
    let tp = existing.clone().unwrap_or(Topic { id: new_id(), server: "https://ntfy.sh".into(), topic: random_topic(), min_priority: 1, enabled: true, ..Default::default() });
    let col = column();

    let g = group(Some(t("Topic")), None);
    let server = adw::EntryRow::builder().title(t("Server")).text(&tp.server).build();
    crate::ui::hint::fits(&server);
    server.add_prefix(&row_tile("network-server-symbolic"));
    g.add(&server);
    let topic = adw::EntryRow::builder().title(t("Topic name")).text(&tp.topic).build();
    crate::ui::hint::fits(&topic);
    topic.add_prefix(&row_tile("ntfyctrl-bell-symbolic"));
    let dice = gtk::Button::builder().icon_name("view-refresh-symbolic").tooltip_text(t("New random name")).valign(gtk::Align::Center).css_classes(["flat"]).build();
    let te = topic.clone();
    dice.connect_clicked(move |_| te.set_text(&random_topic()));
    topic.add_suffix(&dice);
    g.add(&topic);
    let name = adw::EntryRow::builder().title(t("Display name")).text(&tp.display_name).build();
    crate::ui::hint::fits(&name);
    // (The screen reader says the whole of it; on the page the line below does.)
    name.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(t("Name shown (optional)"))]);
    name.add_prefix(&row_tile("tag-symbolic"));
    g.add(&name);
    col.append(&g);
    col.append(&label(&format!("{} {}", t("Letters, digits, - and _, up to 64. Anyone who knows the topic can read and post to it on a public server: pick a name nobody can guess, or use a login."), t("The display name is optional.")), &["field-note"]));

    // The login: none, an access token, or a user and password (kept in the keyring only).
    let g = group(Some(t("Login")), Some(t("For a server or topic that needs one. It's kept in the phone's keyring, never in a file or a backup.")));
    let kind = Rc::new(RefCell::new(if tp.has_auth { 3usize } else { 0usize }));
    let kinds = vec![(0usize, t("None").to_string()), (1, t("Access token").to_string()), (2, t("User name and password").to_string()), (3, t("Keep the saved login").to_string())];
    let token = adw::PasswordEntryRow::builder().title(t("Access token")).build();
    crate::ui::hint::fits(&token);
    let user = adw::EntryRow::builder().title(t("User name")).build();
    crate::ui::hint::fits(&user);
    let pass = adw::PasswordEntryRow::builder().title(t("Password")).build();
    crate::ui::hint::fits(&pass);
    let kind_row = row(t("Login"), None, Some("dialog-password-symbolic"));
    let sync_kind = {
        let (kind, token, user, pass, kr, kinds) = (kind.clone(), token.clone(), user.clone(), pass.clone(), kind_row.clone(), kinds.clone());
        Rc::new(move || {
            let k = *kind.borrow();
            token.set_visible(k == 1);
            user.set_visible(k == 2);
            pass.set_visible(k == 2);
            kr.set_subtitle(&kinds.iter().find(|(v, _)| *v == k).map(|(_, n)| n.clone()).unwrap_or_default());
        })
    };
    sync_kind();
    kind_row.set_activatable(true);
    kind_row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let (w, kind, sync_kind) = (win.clone(), kind.clone(), sync_kind.clone());
        let opts: Vec<(usize, String)> = kinds.iter().filter(|(v, _)| *v != 3 || tp.has_auth).cloned().collect();
        kind_row.connect_activated(move |_| {
            let (kind, sync_kind) = (kind.clone(), sync_kind.clone());
            let cur = *kind.borrow();
            choice_sheet(w.widget(), t("Login"), opts.clone(), Some(cur), move |v| {
                kind.replace(v);
                sync_kind();
            });
        });
    }
    g.add(&kind_row);
    g.add(&token);
    g.add(&user);
    g.add(&pass);
    col.append(&g);

    let g = group(Some(t("Notifications")), None);
    let prio = Rc::new(RefCell::new(tp.min_priority.max(1)));
    let prio_row = row(t("Notify about"), Some(priority_label(tp.min_priority)), Some("funnel-symbolic"));
    prio_row.set_activatable(true);
    prio_row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let (w, prio, pr) = (win.clone(), prio.clone(), prio_row.clone());
        prio_row.connect_activated(move |_| {
            let (prio, pr) = (prio.clone(), pr.clone());
            let cur = *prio.borrow();
            choice_sheet(w.widget(), t("Notify about"), (1u8..=5).map(|p| (p, priority_label(p).to_string())).collect(), Some(cur), move |v| {
                prio.replace(v);
                pr.set_subtitle(priority_label(v));
            });
        });
    }
    g.add(&prio_row);
    let muted = adw::SwitchRow::builder().title(t("Mute")).subtitle(t("Messages are only kept in the history")).active(tp.muted).build();
    muted.add_prefix(&row_tile("notifications-disabled-symbolic"));
    g.add(&muted);
    let enabled = adw::SwitchRow::builder().title(t("Subscribed")).subtitle(t("Off: NtfyCtrl stops listening to this topic")).active(tp.enabled).build();
    enabled.add_prefix(&row_tile("ntfyctrl-stream-symbolic"));
    g.add(&enabled);
    col.append(&g);

    let err = label("", &["error"]);
    err.set_visible(false);
    col.append(&err);

    let page_title = if is_new { t("Add a topic") } else { t("Edit topic") };
    let page = crate::ui::settings::sub_page(page_title, "topic", &scrolled(&col));
    let save = {
        let (w, page, err, tp, form) = (win.clone(), page.clone(), err.clone(), tp.clone(), col.downgrade());
        let (server, topic, name, kind, token, user, pass, prio, muted, enabled) = (server.clone(), topic.clone(), name.clone(), kind.clone(), token.clone(), user.clone(), pass.clone(), prio.clone(), muted.clone(), enabled.clone());
        move || {
            let srv = common::norm_server(&server.text());
            let top = topic.text().trim().to_string();
            let valid_server = gtk::glib::Uri::parse(&srv, gtk::glib::UriFlags::NONE).ok().and_then(|u| u.host()).is_some_and(|h| !h.is_empty());
            let problem = if !valid_server {
                Some(t("That isn't a server address"))
            } else if !common::topic_ok(&top) {
                Some(t("Topic names are letters, digits, - and _, up to 64"))
            } else {
                None
            };
            let k = *kind.borrow();
            let login = match k {
                1 if !token.text().trim().is_empty() => Some(Login::Token(token.text().trim().to_string())),
                2 if !user.text().trim().is_empty() && !pass.text().is_empty() => Some(Login::Basic(user.text().trim().to_string(), pass.text().to_string())),
                1 | 2 => {
                    err.set_label(t("Fill in the login, or choose None"));
                    err.set_visible(true);
                    return;
                }
                _ => None,
            };
            if let Some(p) = problem {
                err.set_label(p);
                err.set_visible(true);
                return;
            }
            if common::load_topics().topics.iter().any(|x| x.id != tp.id && common::norm_server(&x.server) == srv && x.topic == top) {
                err.set_label(t("You already have this topic"));
                err.set_visible(true);
                return;
            }
            let mut n = tp.clone();
            let moved = common::norm_server(&n.server) != srv || n.topic != top;
            n.server = srv;
            n.topic = top;
            n.display_name = name.text().trim().to_string();
            n.min_priority = *prio.borrow();
            n.muted = muted.is_active();
            n.enabled = enabled.is_active();
            n.has_auth = match k {
                0 => false,
                3 => tp.has_auth,
                _ => true,
            };
            // A new topic (or one that moved) starts now: older messages are history, not news.
            if n.added == 0 || moved {
                n.added = common::now();
            }
            let (w, page, id, had_login) = (w.clone(), page.clone(), n.id.clone(), tp.has_auth);
            let busy = form.upgrade().map(|c| Busy::new(&c));
            rt::spawn_local(async move {
                let _busy = busy;
                let forget = k == 0 && had_login;
                if forget && !reach_keyring(&w, &id).await {
                    return;
                }
                let ok_login = match (k, login) {
                    (_, Some(l)) => rt::run(auth::save(id.clone(), l)).await,
                    _ => true,
                };
                if !ok_login {
                    w.toast(if crate::data::guard::full() { t("This couldn't be saved. Is this phone's storage full?") } else { t("Couldn't save the login in the keyring") });
                    return;
                }
                // (Read again: the keyring can take long to answer, and a topic may have changed meanwhile.)
                let mut list = common::load_topics();
                match list.topics.iter_mut().find(|x| x.id == n.id) {
                    Some(x) => *x = n,
                    None => list.topics.push(n),
                }
                if save_topics(list) {
                    // (Only now: a topic that couldn't be saved keeps its login.)
                    if forget {
                        rt::run(auth::forget(id)).await;
                    }
                    w.toast(t("Saved"));
                    if w.nav().visible_page().as_ref() == Some(&page) {
                        w.nav().pop_to_tag("home");
                    }
                } else {
                    w.toast(t("Couldn't save the topic"));
                }
            });
        }
    };
    col.append(&wide_button("document-save-symbolic", t("Save"), true, save));
    if !is_new {
        let (w, id) = (win.clone(), tp.id.clone());
        col.append(&wide_button("mail-send-symbolic", t("Send a test message"), false, move || {
            let (w, id) = (w.clone(), id.clone());
            rt::spawn_local(async move {
                let ok = crate::daemon::send_test(&id, t("Test message from NtfyCtrl")).await;
                w.toast(if ok { t("Sent. It arrives as a notification in a moment.") } else { t("Couldn't send it. Is the server reachable, and are its address and the login right?") });
            });
        }));
        let (w, id, name, had_login, page, form) = (win.clone(), tp.id.clone(), tp.title().to_string(), tp.has_auth, page.clone(), col.downgrade());
        let del = wide_button("user-trash-symbolic", t("Remove topic"), false, move || {
            let (w2, id, page, form) = (w.clone(), id.clone(), page.clone(), form.clone());
            confirm(w.widget(), t("Remove this topic?"), &f("NtfyCtrl stops listening to {name} and forgets its login.", &[("name", &name)]), t("Remove"), true, move || {
                let (w3, id, page) = (w2.clone(), id.clone(), page.clone());
                let busy = form.upgrade().map(|c| Busy::new(&c));
                rt::spawn_local(async move {
                    let _busy = busy;
                    if had_login && !reach_keyring(&w3, &id).await {
                        return;
                    }
                    let mut list = common::load_topics();
                    list.topics.retain(|x| x.id != id);
                    // On the disk first: else the topic would be back at the next start, without its login.
                    if !save_topics(list) {
                        w3.toast(t("This couldn't be saved. Is this phone's storage full?"));
                        return;
                    }
                    if had_login {
                        rt::run(auth::forget(id)).await;
                    }
                    if w3.nav().visible_page().as_ref() == Some(&page) {
                        w3.nav().pop_to_tag("home");
                    }
                });
            });
        });
        del.add_css_class("destructive-icon");
        col.append(&del);
    }
    win.push(&page);
}
