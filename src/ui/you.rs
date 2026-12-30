// SPDX-License-Identifier: GPL-3.0-only
//! You, opened from the profile picture: this phone (NtfyCtrl has no accounts), the way into
//! Settings, the About section every Ctrl app ends with, and Support at the bottom.

use adw::prelude::*;

use crate::i18n::{f, plural, t};
use crate::ui::widgets::*;
use crate::ui::window::Window;

const SPONSOR_URL: &str = "https://github.com/sponsors/VoidedKN0X";
const REPO_URL: &str = "https://github.com/VoidedKN0X/NtfyCtrl-Linux";
const ISSUES_URL: &str = "https://github.com/VoidedKN0X/NtfyCtrl-Linux/issues";
const LICENCE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

/// For checking screens on a device (NTFYCTRL_PAGE).
pub fn open_named(w: &Window, name: &str) {
    match name {
        "you" => w.push(&page(w)),
        #[cfg(feature = "testhooks")]
        "toast" => w.toast("A message that is long enough to wrap over two lines"),
        "settings" => w.push(&crate::ui::settings::page(w)),
        "settings:end" => {
            let p = crate::ui::settings::page(w);
            w.push(&p);
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
                let mut c = p.child();
                while let Some(x) = c {
                    if let Ok(s) = x.clone().downcast::<gtk::ScrolledWindow>() {
                        let a = s.vadjustment();
                        a.set_value(a.upper());
                        break;
                    }
                    c = x.first_child().or_else(|| x.last_child());
                }
            });
        }
        "topic-new" => crate::ui::topics::edit(w, None),
        n if n.starts_with("topic:") => crate::ui::topics::edit(w, Some(&n[6..])),
        n if n.starts_with("tab:") => crate::ui::home::select_tab(&n[4..]),
        "lockon" => crate::ui::lock::enable(w),
        "lockoff" => crate::ui::lock::disable(w),
        "lockchange" => crate::ui::lock::change(w),
        _ => {}
    }
}

/// The phone's name as the system knows it (hostnamectl's pretty name), else its model.
pub fn device_name() -> String {
    let pretty = std::fs::read_to_string("/etc/machine-info").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("PRETTY_HOSTNAME=").map(|v| v.trim_matches('"').to_string())));
    let model = std::fs::read_to_string("/proc/device-tree/model").ok().map(|s| s.trim_matches(char::from(0)).trim().to_string());
    pretty.filter(|s| !s.is_empty()).or(model.filter(|s| !s.is_empty())).unwrap_or_default()
}

/// Initials of the phone's name ("Fairphone 6" → "F6"), the stand-in for a profile picture.
pub fn initials_of(name: &str) -> String {
    let s: String = name.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).take(2).filter_map(|p| p.chars().next()).collect::<String>().to_uppercase();
    if s.is_empty() { "NC".into() } else { s }
}

fn os_name() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        .unwrap_or_else(|| "Linux".into())
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    let head = ctrl_label(t("Profile"));
    head.set_xalign(0.0);
    head.set_margin_start(8);
    col.append(&head);
    let name = device_name();
    let card = hbox(16);
    card.set_margin_top(10);
    card.set_margin_bottom(14);
    card.set_margin_start(4);
    let tile = gtk::Box::builder().css_classes(["avatar-tile"]).build();
    tile.append(&gtk::Label::builder().label(initials_of(&name)).css_classes(["avatar-initials"]).hexpand(true).build());
    // A 68 square, also beside a name of several lines: the spare room goes to the name.
    tile.set_hexpand(false);
    tile.set_valign(gtk::Align::Center);
    card.append(&tile);
    let who = vbox(4);
    who.set_hexpand(true);
    who.set_valign(gtk::Align::Center);
    who.append(&gtk::Label::builder().label(if name.is_empty() { t("This phone").to_string() } else { name.clone() }).xalign(0.0).wrap(true).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["title-2"]).build());
    let n = ntfyctrl_common::load_topics().topics.len() as i64;
    let topics = if n == 0 { t("No topics of your own yet").to_string() } else { plural(n, "{n} topic of your own", "{n} topics of your own", &[]) };
    who.append(&label(&[os_name(), topics].join(t(" · ")), &["mono", "dim-label"]));
    card.append(&who);
    col.append(&card);

    let g = group(Some(t("App")), None);
    let w = win.clone();
    g.add(&nav_row(t("Settings"), Some(t("Appearance, privacy and security, the service, permissions and backups")), Some("ntfyctrl-tune-symbolic"), move || w.push(&crate::ui::settings::page(&w))));
    col.append(&g);

    let g = group(Some(t("About")), None);
    let w = win.clone();
    g.add(&nav_row(t("Report a bug"), Some(t("Found a problem or have an idea? Open an issue on GitHub")), Some("ntfyctrl-bug-symbolic"), move || open_uri(w.widget(), ISSUES_URL)));
    let w = win.clone();
    g.add(&nav_row(t("Source code"), Some("github.com/VoidedKN0X/NtfyCtrl-Linux"), Some("ntfyctrl-code-symbolic"), move || open_uri(w.widget(), REPO_URL)));
    let w = win.clone();
    let lic = action_row(t("Licence"), Some(t("GNU General Public License v3.0")), Some("ntfyctrl-gavel-symbolic"), move || open_uri(w.widget(), LICENCE_URL));
    lic.add_suffix(&gtk::Label::builder().label("GPL-3.0").css_classes(["mono", "dim-label"]).build());
    g.add(&lic);
    col.append(&g);

    let foot = vbox(12);
    foot.set_margin_top(18);
    let w = win.clone();
    foot.append(&wide_button("ntfyctrl-heart-symbolic", t("Support NtfyCtrl"), true, move || open_uri(w.widget(), SPONSOR_URL)));
    foot.append(&gtk::Label::builder().label(t("NtfyCtrl is free and open source. Sponsor development on GitHub")).justify(gtk::Justification::Center).wrap(true).css_classes(["dim-label", "caption"]).build());
    foot.append(&gtk::Label::builder().label(t("Google-free · Telemetry-free · arm64").to_uppercase()).justify(gtk::Justification::Center).wrap(true).css_classes(["footer-badges"]).build());
    foot.append(&gtk::Label::builder().label(f("NtfyCtrl {version} · VKNXWorks", &[("version", &env!("CARGO_PKG_VERSION"))])).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).css_classes(["mono", "dim-label"]).build());
    col.append(&foot);

    let tv = adw::ToolbarView::new();
    // CtrlBackBar with no title and a close button; "Profile" is the first section label.
    tv.add_top_bar(&BackBar::with_icon("", None, "window-close-symbolic", t("Close"), None).hb);
    tv.set_content(Some(&scrolled(&col)));
    adw::NavigationPage::builder().title(t("You")).child(&tv).build()
}
