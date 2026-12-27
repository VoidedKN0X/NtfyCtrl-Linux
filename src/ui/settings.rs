// SPDX-License-Identifier: GPL-3.0-only
//! Settings: the look, privacy and security with the app lock, the service, permissions, and backing
//! up and restoring the settings.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::backup::{self, BackupError};
use crate::data::{fprint, lock};
use crate::data::settings::{self, LOCK_TIMEOUTS};
use crate::events::{self, Event};
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn sub_page(title: &str, _tag: &str, child: &impl IsA<gtk::Widget>) -> adw::NavigationPage {
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(title, None, None).hb);
    tv.set_content(Some(child));
    adw::NavigationPage::builder().title(title).child(&tv).build()
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    build(win, &col);
    let page = sub_page(t("Settings"), "settings", &scrolled(&col));
    for e in [Event::Settings, Event::Lock] {
        let (w, c) = (win.clone(), col.clone());
        events::on(e, &col, move |_| rebuild_keeping_scroll(&w, &c));
    }
    page
}

fn rebuild_keeping_scroll(win: &Window, c: &gtk::Box) {
    let sc = c.ancestor(gtk::ScrolledWindow::static_type()).and_then(|s| s.downcast::<gtk::ScrolledWindow>().ok());
    let v = sc.as_ref().map(|s| s.vadjustment().value());
    clear(c);
    build(win, c);
    if let (Some(s), Some(v)) = (sc, v) {
        glib::idle_add_local_once(move || s.vadjustment().set_value(v));
    }
}

/// A row that shows its current choice and picks another in a bottom sheet.
fn choice<T: Clone + PartialEq + 'static>(win: &Window, title: &str, icon_name: &str, options: Vec<(T, String)>, selected: T, on: impl Fn(T) + 'static) -> adw::ActionRow {
    let current = options.iter().find(|(v, _)| *v == selected).map(|(_, n)| n.clone()).unwrap_or_default();
    let (w, title2) = (win.clone(), title.to_string());
    let on = Rc::new(on);
    nav_row(title, Some(&current), Some(icon_name), move || {
        let on = on.clone();
        choice_sheet(w.widget(), &title2, options.clone(), Some(selected.clone()), move |v| on(v));
    })
}

pub fn theme_name(k: &str) -> &'static str {
    match k {
        "light" => t("Light"),
        "dark" => t("Dark"),
        "black" => t("Pure black"),
        _ => t("Follow system"),
    }
}

pub fn lock_timeout_label(s: i64) -> &'static str {
    match s {
        0 => t("As soon as you leave the app"),
        60 => t("After 1 minute away"),
        300 => t("After 5 minutes away"),
        900 => t("After 15 minutes away"),
        3600 => t("After 1 hour away"),
        _ => t("Only when the app restarts"),
    }
}

fn build(win: &Window, col: &gtk::Box) {
    let s = settings::load();

    // ----- Appearance -----
    let g = group(Some(t("Appearance")), None);
    g.add(&choice(win, t("Theme"), "weather-clear-night-symbolic", crate::theme::CHOICES.iter().map(|(k, _)| (k.to_string(), theme_name(k).to_string())).collect(), s.theme.clone(), |c| {
        settings::update(|s| s.theme = c.clone());
        crate::theme::apply(&c);
    }));
    col.append(&g);

    privacy_group(win, col, &s);

    // ----- Service -----
    let g = group(Some(t("Service")), Some(t("NtfyCtrl's service has no window: it holds the connections to your ntfy servers, wakes a Ctrl app only when there is something for it to do, and posts the notifications. It uses a few MB of memory and wakes the phone only for messages and the apps' check times, all at once.")));
    let w = win.clone();
    let login = switch_row(t("Run in the background"), Some(t("NtfyCtrl's small service delivers the notifications while the apps are closed and starts at login (a systemd user service). Off: it's stopped, and the Ctrl apps handle their own notifications again.")), Some("system-run-symbolic"), crate::daemon::starts_at_login(), move |on| {
        if !crate::daemon::set_starts_at_login(on) {
            w.toast(t("Couldn't change it"));
        }
    });
    login.set_sensitive(!crate::test_mode());
    g.add(&login);
    let w = win.clone();
    g.add(&switch_row(t("Take over the Ctrl apps' notifications"), Some(t("Each Ctrl app with notifications hands its ntfy topic and background checks over the next time it starts")), Some("ntfyctrl-apps-symbolic"), crate::daemon::handover(), move |on| {
        if !crate::daemon::set_handover(on) {
            w.toast(t("Couldn't change it"));
        }
        events::emit(&Event::Settings);
    }));
    col.append(&g);

    // ----- Permissions -----
    let g = group(Some(t("Permissions")), None);
    g.add(&row(t("Notifications"), Some(t("Allowed: Phosh shows NtfyCtrl's notifications, and the Ctrl apps' ones under each app's own name and icon")), Some("preferences-system-notifications-symbolic")));
    col.append(&g);

    backup_group(win, col);
}

fn privacy_group(win: &Window, col: &gtk::Box, s: &settings::Settings) {
    let g = group(Some(t("Privacy and security")), Some(t("NtfyCtrl has no analytics or tracking. It only connects to the ntfy servers of your topics and the Ctrl apps' topics.")));
    let w = win.clone();
    let sw = switch_row(t("App lock"), Some(t("Ask for an app PIN (and optionally your fingerprint) when opening NtfyCtrl. Notifications keep arriving while it's locked.")), Some("system-lock-screen-symbolic"), lock::enabled(), move |on| {
        if on == lock::enabled() {
            return;
        }
        if on {
            crate::ui::lock::enable(&w);
        } else {
            crate::ui::lock::disable(&w);
        }
    });
    // Back on Settings without finishing the PIN page: the switch shows the real state.
    sw.connect_map(|r| r.set_active(lock::enabled()));
    g.add(&sw);
    if lock::enabled() {
        let w = win.clone();
        g.add(&nav_row(t("Change app PIN"), Some(&f("At least {n} digits, separate from your phone's PIN", &[("n", &lock::PIN_MIN)])), Some("dialog-password-symbolic"), move || crate::ui::lock::change(&w)));
        let fp_on = lock::fingerprint_enabled();
        let fp = switch_row(t("Unlock with fingerprint"), Some(t("Your fingerprint, checked by the phone itself. The PIN is still needed after a restart and every 72 hours.")), Some("auth-fingerprint-symbolic"), fp_on, {
            let w = win.clone();
            move |on| {
                if on == lock::fingerprint_enabled() {
                    return;
                }
                if !on {
                    rt::spawn_local(async { rt::run(lock::disable_fingerprint()).await });
                    return;
                }
                let (w2, stays) = (w.clone(), crate::ui::lock::page_stays(&w));
                crate::ui::lock::before_fingerprint(&w, std::rc::Rc::new(move |at| {
                    if lock::locks() != at {
                        return;
                    }
                    // Confirm your fingerprint once before it can unlock.
                    let (w, stays) = (w2.clone(), stays.clone());
                    w.toast(t("Touch the fingerprint sensor"));
                    rt::spawn_local(async move {
                        let front = w.widget().clone();
                        let matched = fprint::ask(None, || lock::locks() == at && front.is_active() && stays()).await == fprint::Answer::Match;
                        let fingers = if matched { fprint::fingers().await } else { None };
                        let ok = lock::locks() == at && rt::run(lock::enable_fingerprint(fingers)).await;
                        if lock::locks() != at {
                            return;
                        }
                        if !ok {
                            w.toast(t("Couldn't set up fingerprint unlock"));
                        }
                        events::emit(&Event::Settings);
                    });
                }));
            }
        });
        // Left without the PIN: the switch shows the real state again.
        fp.connect_map(|r| r.set_active(lock::fingerprint_enabled()));
        if !fp_on {
            let fp2 = fp.clone();
            fp.set_sensitive(false);
            rt::spawn_local(async move {
                let have = fprint::available().await;
                fp2.set_sensitive(have);
                if !have {
                    fp2.set_subtitle(t("Set up a fingerprint on this phone first"));
                }
            });
        }
        g.add(&fp);
        g.add(&choice(win, t("Lock again"), "alarm-symbolic", LOCK_TIMEOUTS.iter().map(|s| (*s, lock_timeout_label(*s).to_string())).collect(), s.lock_timeout, |v| {
            settings::update(|s| s.lock_timeout = v);
        }));
    }
    // As on Android, the look's two switches sit at the end of this group.
    g.add(&switch_row(t("Colour from wallpaper"), Some(t("Use your wallpaper's colour as the accent instead of this app's own")), Some("preferences-color-symbolic"), s.wallpaper_colour, |on| {
        let s = settings::update(|s| s.wallpaper_colour = on);
        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
    }));
    g.add(&switch_row(t("Reduce transparency"), Some(t("Solid panels instead of glass, nothing blurred")), Some("view-restore-symbolic"), s.reduce_transparency, |on| {
        let s = settings::update(|s| s.reduce_transparency = on);
        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
    }));
    col.append(&g);
}

fn backup_group(win: &Window, col: &gtk::Box) {
    let g = group(Some(t("Back up and restore")), Some(t("Never in the file: topic logins, the app PIN, the message history, or the Ctrl apps' own settings.")));
    let w = win.clone();
    g.add(&action_row(t("Save settings to a file"), Some(t("The look, the app lock's timing and your topics")), Some("document-save-symbolic"), move || export(&w)));
    let w = win.clone();
    g.add(&action_row(t("Restore settings from a file"), Some(t("Shows what's in the file first")), Some("document-open-symbolic"), move || {
        lock::expect_return();
        let d = gtk::FileDialog::builder().modal(true).build();
        let w2 = w.clone();
        d.open(Some(w.widget()), gio::Cancellable::NONE, move |res| {
            let Ok(file) = res else { return };
            let w3 = w2.clone();
            rt::spawn_local(async move {
                let r = rt::thread(move || -> Result<String, BackupError> {
                    let s = file.read(gio::Cancellable::NONE).map_err(|_| BackupError::NotValid)?;
                    let mut out = vec![];
                    loop {
                        let b = s.read_bytes(16384, gio::Cancellable::NONE).map_err(|_| BackupError::NotValid)?;
                        if b.is_empty() {
                            break;
                        }
                        out.extend_from_slice(&b);
                        if out.len() > backup::MAX_BYTES {
                            return Err(BackupError::NotValid);
                        }
                    }
                    Ok(String::from_utf8_lossy(&out).to_string())
                })
                .await;
                let Ok(text) = r else {
                    w3.toast(t("Couldn't read the file"));
                    return;
                };
                match backup::parse(&text) {
                    Err(BackupError::TooNew) => w3.toast(t("This file is from a newer NtfyCtrl. Update the app first.")),
                    Err(BackupError::NotValid) => w3.toast(t("This isn't an NtfyCtrl settings file")),
                    Ok(c) => restore_question(&w3, c),
                }
            });
        });
    }));
    col.append(&g);
}

fn export(win: &Window) {
    lock::expect_return();
    let fd = gtk::FileDialog::builder().initial_name(format!("ntfyctrl-settings-{}.json", crate::ui::util::today_iso())).modal(true).build();
    let w = win.clone();
    fd.save(Some(win.widget()), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let w2 = w.clone();
        rt::spawn_local(async move {
            let ok = rt::thread(move || {
                let now = glib::DateTime::now_local().ok().and_then(|d| d.format_iso8601().ok()).map(|s| s.to_string()).unwrap_or_default();
                let text = backup::export(&now);
                file.replace_contents(text.as_bytes(), None, false, gio::FileCreateFlags::REPLACE_DESTINATION, gio::Cancellable::NONE).is_ok()
            })
            .await;
            w2.toast(if ok { t("Settings saved") } else { t("Couldn't save the file") });
        });
    });
}

fn restore_question(win: &Window, c: backup::Contents) {
    let when = if c.created_at.is_empty() { "?".to_string() } else { c.created_at.clone() };
    let body = f("Saved on {date}.\n\nYour settings are replaced; the app lock never waits longer than now. Topics in the file that aren't here yet are added ({n}); topics with a login need it typed again.", &[("date", &when), ("n", &c.topics.len())]);
    let w = win.clone();
    let c = std::sync::Arc::new(c);
    confirm(win.widget(), t("Restore these settings?"), &body, t("Restore"), false, move || {
        let (w, c) = (w.clone(), c.clone());
        rt::spawn_local(async move {
            let c2 = c.clone();
            let r = rt::thread(move || backup::restore(&c2)).await;
            let s = settings::load();
            crate::theme::apply(&s.theme);
            crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
            crate::daemon::reload();
            events::emit(&Event::Topics);
            events::emit(&Event::Settings);
            if !r.saved {
                w.toast(t("This couldn't be saved. Is this phone's storage full?"));
                return;
            }
            w.toast(&f("Settings restored. Topics added: {added} (already here: {kept}).", &[("added", &r.topics_added), ("kept", &r.topics_kept)]));
        });
    });
}
