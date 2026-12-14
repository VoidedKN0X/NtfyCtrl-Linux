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
    let weak = w.downgrade();
    LISTENERS.with(|l| {
        l.borrow_mut().push((
            e,
            Box::new(move |ev| {
                if weak.upgrade().is_none() {
                    return false;
                }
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
