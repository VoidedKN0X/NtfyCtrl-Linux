// SPDX-License-Identifier: GPL-3.0-only
//! The three tabs on the floating glass tab bar: Overview (the service and the Ctrl apps it serves),
//! Topics (yours, and the Ctrl apps') and History (the latest messages). The profile picture at the
//! top right opens You (Settings and About).

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::t;
use crate::ui::widgets::*;
use crate::ui::window::Window;

thread_local! {
    static STACK: std::cell::RefCell<Option<adw::ViewStack>> = const { std::cell::RefCell::new(None) };
}

/// The profile picture (ProfileButton): a person on a square tile, with the accent badge while the
/// app lock is on.
pub fn profile_button(win: &Window) -> gtk::Widget {
    let b = gtk::Button::builder().icon_name("avatar-default-symbolic").css_classes(["profile-button"]).tooltip_text(t("You")).valign(gtk::Align::Center).build();
    let w = win.clone();
    b.connect_clicked(move |_| w.push(&crate::ui::you::page(&w)));
    let o = gtk::Overlay::new();
    o.set_child(Some(&b));
    let badge = gtk::Box::builder().css_classes(["profile-badge"]).halign(gtk::Align::End).valign(gtk::Align::Start).can_target(false).visible(crate::data::lock::enabled()).build();
    o.add_overlay(&badge);
    let bd = badge.clone();
    crate::events::on(crate::events::Event::Lock, &o, move |_| bd.set_visible(crate::data::lock::enabled()));
    o.set_valign(gtk::Align::Center);
    o.upcast()
}

/// A tab: the top row (CtrlTopBar: wordmark, profile), the tab's title and its scrolling column.
pub fn tab(win: &Window, title: &str, col: &gtk::Box) -> gtk::Box {
    let root = vbox(0);
    let top = hbox(8);
    top.add_css_class("app-top");
    let mark = gtk::Label::builder().label("NtfyCtrl").css_classes(["wordmark"]).hexpand(true).xalign(0.0).build();
    top.append(&mark);
    top.append(&profile_button(win));
    root.append(&top);
    let head = gtk::Label::builder().label(title).xalign(0.0).css_classes(["tab-title"]).build();
    head.set_margin_start(20);
    head.set_margin_end(20);
    head.set_margin_top(6);
    head.set_margin_bottom(6);
    let inner = vbox(0);
    inner.append(&head);
    inner.append(col);
    col.add_css_class("list-pad");
    let sc = scrolled(&inner);
    sc.add_css_class("tab-content");
    root.append(&sc);
    root
}

/// The floating tab bar (CtrlBottomBar): a pill only as wide as its tabs, centred, in the see-through
/// bar tone. The selected tab is a soft pill of a deeper accent tone with its icon and name; the
/// others show just their icon.
fn tab_bar(stack: &adw::ViewStack, tabs: &[(&'static str, &'static str, &'static str)]) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    bar.add_css_class("ctrl-tabbar");
    bar.set_halign(gtk::Align::Center);
    bar.set_valign(gtk::Align::End);
    let mut parts: Vec<(&'static str, gtk::Button, gtk::Image, gtk::Label)> = vec![];
    for (name, title, icon_name) in tabs {
        let img = gtk::Image::from_icon_name(icon_name);
        // Shortens (…) before the floating bar gets wider than the screen (large text, long translations).
        let label = gtk::Label::builder().label(*title).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["ctrl-tab-label"]).build();
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        inner.set_halign(gtk::Align::Center);
        inner.append(&img);
        inner.append(&label);
        let b = gtk::Button::builder().child(&inner).css_classes(["ctrl-tab"]).tooltip_text(*title).build();
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        let (st, n) = (stack.clone(), *name);
        b.connect_clicked(move |_| {
            if st.visible_child_name().as_deref() != Some(n) {
                crate::app::haptic(crate::haptic::TOUCH);
            } else if let Some(page) = st.visible_child() {
                // The tab you are on: back to the top of its list.
                to_top(&page);
            }
            st.set_visible_child_name(n);
        });
        bar.append(&b);
        parts.push((name, b, img, label));
    }
    let update = move |st: &adw::ViewStack| {
        let cur = st.visible_child_name();
        for (name, b, img, label) in &parts {
            let sel = cur.as_deref() == Some(*name);
            if sel {
                b.add_css_class("selected");
            } else {
                b.remove_css_class("selected");
            }
            img.set_pixel_size(if sel { 18 } else { 20 });
            label.set_visible(sel);
            b.set_has_tooltip(!sel);
        }
    };
    update(stack);
    stack.connect_visible_child_name_notify(update);
    bar
}

pub fn select_tab(name: &str) {
    STACK.with(|s| {
        if let Some(st) = s.borrow().as_ref() {
            st.set_visible_child_name(name);
        }
    });
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let stack = adw::ViewStack::new();
    // (Each tab as high as it needs to be, not as the highest of them: with the keyboard open there is little height.)
    stack.set_vhomogeneous(false);
    stack.add_titled_with_icon(&crate::ui::overview::view(win), Some("overview"), t("Overview"), "ntfyctrl-stream-symbolic");
    stack.add_titled_with_icon(&crate::ui::topics::view(win), Some("topics"), t("Topics"), "ntfyctrl-bell-symbolic");
    stack.add_titled_with_icon(&crate::ui::history::view(win), Some("history"), t("History"), "ntfyctrl-history-symbolic");
    let bar = tab_bar(&stack, &[("overview", t("Overview"), "ntfyctrl-stream-symbolic"), ("topics", t("Topics"), "ntfyctrl-bell-symbolic"), ("history", t("History"), "ntfyctrl-history-symbolic")]);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    // It floats over the page with the page blurred behind it (blurbar.rs, Android's bar blur).
    let bar_blur = crate::ui::blurbar::BlurBar::new(&bar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    crate::ui::room::bar(win.widget(), &bar_blur);
    // Nothing is focused when a tab opens, so no text field opens the keyboard by itself. (The field of an
    // open question keeps the cursor.)
    {
        let unfocus = |st: &adw::ViewStack| {
            if let Some(root) = st.root().filter(|r| r.downcast_ref::<adw::ApplicationWindow>().is_none_or(|w| w.visible_dialog().is_none())) {
                root.set_focus(None::<&gtk::Widget>);
            }
        };
        stack.connect_visible_child_notify(unfocus);
        // After the window has picked its first focus.
        stack.connect_map(move |st| {
            let st = st.clone();
            gtk::glib::idle_add_local_once(move || unfocus(&st));
        });
    }
    // NTFYCTRL_TEST_FRAMES=12: after 12 s, scrolls the visible list for 4 s and prints the frame times.
    #[cfg(feature = "testhooks")]
    if crate::test_mode() {
        crate::ui::frametest::schedule(&stack, "NTFYCTRL_TEST_FRAMES");
    }
    STACK.with(|s| s.replace(Some(stack.clone())));
    // For checking screens on a device: NTFYCTRL_TAB=topics|history, NTFYCTRL_PAGE=you|settings|…
    if let Ok(tab) = hook!("NTFYCTRL_TAB") {
        stack.set_visible_child_name(&tab);
    }
    if let Ok(p) = hook!("NTFYCTRL_PAGE") {
        unsafe { std::env::remove_var("NTFYCTRL_PAGE") };
        // Steps separated by ";" run one after another, 1.2 s apart.
        let steps: Rc<std::cell::RefCell<Vec<String>>> = Rc::new(std::cell::RefCell::new(p.split(';').map(String::from).rev().collect()));
        let w = win.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(1200), move || {
            if crate::data::lock::enabled() && crate::data::lock::is_locked() {
                return gtk::glib::ControlFlow::Continue;
            }
            let next = steps.borrow_mut().pop();
            match next {
                Some(step) => {
                    crate::ui::you::open_named(&w, &step);
                    gtk::glib::ControlFlow::Continue
                }
                None => gtk::glib::ControlFlow::Break,
            }
        });
    }
    adw::NavigationPage::builder().title("NtfyCtrl").tag("home").child(&overlay).build()
}

/// Scrolls the tab's main list back to its top (a tap on the tab that is already open): the first
/// scrolled list on screen under `page` that isn't at its top. Animated over a quarter of a second;
/// at once when animations are off or the way is long. At the top already: nothing happens.
///
/// A tab with no scrolled list under it at all says so in the log: either it is one fixed page, or the
/// handler was given a stack that doesn't hold the tabs' pages and does nothing (MapsCtrl 1.0.11).
fn to_top(page: &gtk::Widget) {
    use adw::prelude::*;
    let mut lists = 0;
    let mut queue = std::collections::VecDeque::from([page.clone()]);
    while let Some(w) = queue.pop_front() {
        if !w.is_mapped() {
            continue;
        }
        if let Some(sc) = w.downcast_ref::<gtk::ScrolledWindow>() {
            lists += 1;
            let adj = sc.vadjustment();
            let from = adj.value();
            if from > adj.lower() {
                let animate = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) && from - adj.lower() < 20.0 * adj.page_size().max(1.0);
                if animate {
                    let (a2, to) = (adj.clone(), adj.lower());
                    let target = adw::CallbackAnimationTarget::new(move |v| a2.set_value(v));
                    adw::TimedAnimation::builder().widget(sc).value_from(from).value_to(to).duration(250).easing(adw::Easing::EaseOutCubic).target(&target).build().play();
                } else {
                    adj.set_value(adj.lower());
                }
                return;
            }
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            c = x.next_sibling();
            queue.push_back(x);
        }
    }
    if lists == 0 {
        gtk::glib::g_warning!("tab-to-top", "no scrolled list under the open tab: nothing to scroll");
    }
}
