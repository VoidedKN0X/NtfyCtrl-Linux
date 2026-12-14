// SPDX-License-Identifier: GPL-3.0-only
//! Changes the screens follow: settings, the app lock and your topics. Listeners live as long as
//! their widget (main thread only).

use std::cell::RefCell;

use gtk::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Settings,
    Lock,
    Topics,
}

type Listener = (Event, Box<dyn Fn(&Event) -> bool>);

thread_local! {
    static LISTENERS: RefCell<Vec<Listener>> = const { RefCell::new(vec![]) };
}

/// [f] runs on every [e] while [w] is alive.
pub fn on(e: Event, w: &impl IsA<gtk::Widget>, f: impl Fn(&Event) + 'static) {
    // Listeners usually hold their screen (the closure keeps the widgets it fills), so a closed
    // screen would never be freed: when [w] loses its parent (its page was closed) and doesn't get
    // one back right away, the listener lets go of [f] at once.
    let weak = w.downgrade();
    let slot: std::rc::Rc<std::cell::RefCell<Option<std::rc::Rc<dyn Fn(&Event)>>>> = std::rc::Rc::new(std::cell::RefCell::new(Some(std::rc::Rc::new(f))));
    let s2 = slot.clone();
    // Watched from the next main-loop turn on: being put into its first parent isn't a change
    // (and a notify::parent handler running inside that first set_parent crashed GTK).
    let w0 = w.upcast_ref::<gtk::Widget>().downgrade();
    gtk::glib::idle_add_local_once(move || {
        let Some(w0) = w0.upgrade() else { return };
        w0.connect_notify_local(Some("parent"), move |w, _| {
            if w.parent().is_some() {
                return;
            }
            let (weak, s3) = (w.downgrade(), s2.clone());
            gtk::glib::idle_add_local_once(move || {
                if weak.upgrade().is_none_or(|w| w.parent().is_none() && !w.is::<gtk::Root>()) {
                    s3.borrow_mut().take();
                }
            });
        });
    });
    LISTENERS.with(|l| {
        l.borrow_mut().push((
            e,
            Box::new(move |ev| {
                if weak.upgrade().is_none() {
                    return false;
                }
                // No borrow is held while it runs (it may close its own screen).
                let Some(f) = slot.borrow().clone() else { return false };
                f(ev);
                true
            }),
        ))
    });
}

pub fn emit(e: &Event) {
    let list = LISTENERS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    let mut kept = Vec::with_capacity(list.len());
    for (ev, f) in list {
        if ev != *e || f(e) {
            kept.push((ev, f));
        }
    }
    LISTENERS.with(|l| {
        let mut cur = l.borrow_mut();
        kept.append(&mut cur);
        *cur = kept;
    });
}
