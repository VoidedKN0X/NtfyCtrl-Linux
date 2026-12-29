// SPDX-License-Identifier: GPL-3.0-only
//! The window: navigation, toasts, the app lock, and what a notification or the command line asked for.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::t;
use crate::data::lock;

/// Something to do once NtfyCtrl is unlocked.
#[derive(Clone, Debug)]
pub enum Pending {
    /// One of your topics' messages (a tapped notification).
    Topic(String),
    /// A tab ("overview", "topics", "history"), from the app grid's actions.
    Tab(String),
}

#[derive(Clone)]
pub struct Window(Rc<Inner>);

struct Inner {
    win: adw::ApplicationWindow,
    nav: adw::NavigationView,
    toasts: adw::ToastOverlay,
    pending: RefCell<Vec<Pending>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Window>> = const { RefCell::new(None) };
}

impl Window {
    pub fn new(app: &adw::Application) -> Self {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let win = adw::ApplicationWindow::builder().application(app).title("NtfyCtrl").default_width(400).default_height(800).width_request(360).height_request(120).build();
        crate::ui::cover::install(&win, &toasts);
        crate::ui::calm::dialogs(&win);
        crate::ui::inview::pages(&win);
        crate::ui::touchtext::install(&win);
        if crate::test_mode() {
            win.set_title(Some("NtfyCtrl (test)"));
        }
        win.connect_close_request(|_| {
            lock::left_app();
            CURRENT.with(|c| c.replace(None));
            glib::Propagation::Proceed
        });
        win.connect_is_active_notify(|w| {
            let Some(me) = Window::current() else { return };
            if !w.is_active() {
                lock::left_app();
            } else {
                if lock::needs_unlock() {
                    me.show_lock();
                }
                lock::here();
            }
        });
        crate::ui::release::watch(&win, &nav);
        let this = Self(Rc::new(Inner { win, nav, toasts, pending: RefCell::new(vec![]) }));
        CURRENT.with(|c| c.replace(Some(this.clone())));
        this
    }

    pub fn current() -> Option<Window> {
        CURRENT.with(|c| c.borrow().clone())
    }
    pub fn present(&self) {
        self.0.win.present();
    }
    pub fn widget(&self) -> &adw::ApplicationWindow {
        &self.0.win
    }
    pub fn nav(&self) -> &adw::NavigationView {
        &self.0.nav
    }
    pub fn push(&self, p: &adw::NavigationPage) {
        self.0.nav.push(p);
    }
    /// Messages sit above the floating tab bar while the tabs show, not on it.
    fn lift_toasts(&self) {
        if self.0.nav.visible_page().and_then(|p| p.tag()).is_some_and(|t| t == "home") {
            self.0.toasts.add_css_class("above-bar");
        } else {
            self.0.toasts.remove_css_class("above-bar");
        }
    }
    pub fn toast(&self, t: &str) {
        // A long text wraps instead of being cut off at the edge of the message.
        let toast = adw::Toast::new("");
        // Fewer characters a line when the text is large, or the message is measured wider than the screen,
        // too low for its lines, and the first and last line are cut off.
        let chars = (30.0 * 98304.0 / gtk::Settings::default().map_or(98304, |s| s.gtk_xft_dpi()).max(98304) as f64) as i32;
        let label = gtk::Label::builder().label(t).wrap(t.chars().count() as i32 > chars).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(chars).justify(gtk::Justification::Center).build();
        toast.set_custom_title(Some(&label));
        toast.set_timeout(4);
        self.lift_toasts();
        self.0.toasts.add_toast(toast);
    }

    pub fn start(&self) {
        if lock::needs_unlock() {
            lock::lock();
        }
        self.show_main();
        if lock::enabled() && lock::is_locked() {
            self.show_lock();
        }
        tell_unreadable(&self.0.win);
        let me = self.clone();
        crate::saved::on_failure(move || {
            let now = me.widget().is_visible() && !(crate::data::lock::enabled() && crate::data::lock::is_locked());
            if now {
                me.toast(crate::i18n::t("This couldn't be saved. Is this phone's storage full?"));
            }
            now
        });
        crate::saved::later();
        // Long runs and large text (NTFYCTRL_TEST_SOAK, NTFYCTRL_TEST_FONT / CTRL_FONT_SCALE).
        #[cfg(feature = "testhooks")]
        {
            let mut steps: Vec<crate::ui::soak::Step> = vec![];
            for n in ["tab:overview", "settings", "tab:topics", "topic-new", "tab:history", "you", "settings:end", "topic:1"] {
                let w = self.clone();
                steps.push((n, Rc::new(move || crate::ui::you::open_named(&w, n))));
            }
            crate::ui::soak::start(&self.0.win, "NTFYCTRL_TEST_SOAK", "NTFYCTRL_TEST_FONT", steps);
        }
    }

    pub fn show_main(&self) {
        self.0.nav.replace(&[crate::ui::home::page(self)]);
        self.run_pending();
    }

    pub fn show_lock(&self) {
        if crate::ui::cover::shown(&self.0.win) {
            return;
        }
        lock::lock();
        crate::events::emit(&crate::events::Event::Lock);
        // Pages and dialogs stay, with what was typed: the cover hides them.
        crate::ui::lock::lock_screen(self);
    }

    pub fn unlocked(&self) {
        crate::events::emit(&crate::events::Event::Lock);
        self.run_pending();
    }

    pub fn queue(&self, p: Pending) {
        self.0.pending.borrow_mut().push(p);
    }

    pub fn open(&self, p: Pending) {
        self.0.pending.borrow_mut().push(p);
        self.run_pending();
    }

    fn run_pending(&self) {
        if lock::enabled() && lock::is_locked() {
            return;
        }
        let list = std::mem::take(&mut *self.0.pending.borrow_mut());
        for p in list {
            match p {
                Pending::Topic(id) => {
                    if let Some(h) = self.0.nav.find_page("home") {
                        self.0.nav.pop_to_page(&h);
                    }
                    crate::ui::history::show_topic(&id);
                    crate::ui::home::select_tab("history");
                }
                Pending::Tab(name) => {
                    if let Some(h) = self.0.nav.find_page("home") {
                        self.0.nav.pop_to_page(&h);
                    }
                    crate::ui::home::select_tab(&name);
                }
            }
        }
    }
}

/// Says once what of the app's own files couldn't be read.
/// Not behind the app lock: the note stays until it is unlocked (lock.rs asks again then).
pub fn tell_unreadable(win: &adw::ApplicationWindow) {
    if crate::ui::cover::shown(win) {
        return;
    }
    crate::ui::unreadable::tell(win, &[
        (ntfyctrl_common::settings_file(), t("Settings: some are back to what they were at the start. Check them.")),
        (ntfyctrl_common::topics_file(), t("Topics: some may be missing. Add them again.")),
        (crate::data::lock::lost_file(), t("App lock: what it saved was damaged, so the lock is off now. Set a PIN again.")),
    ]);
}
