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

/// Weak: [on]'s widget keeps the closure (release::tie), so a closed screen goes with it.
type Listener = (Event, std::rc::Weak<dyn Fn(&Event)>);

thread_local! {
    static LISTENERS: RefCell<Vec<Listener>> = const { RefCell::new(vec![]) };
}

/// [f] runs on every [e] while [w] is alive: [w] keeps [f], the list only a weak reference, so
/// [f] holding [w]'s screen doesn't keep a closed screen alive.
pub fn on(e: Event, w: &impl IsA<gtk::Widget>, f: impl Fn(&Event) + 'static) {
    let f: std::rc::Rc<dyn Fn(&Event)> = std::rc::Rc::new(f);
    let weak = crate::ui::release::tie(w, f);
    LISTENERS.with(|l| l.borrow_mut().push((e, weak)));
}

pub fn emit(e: &Event) {
    let list = LISTENERS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    let mut kept = Vec::with_capacity(list.len());
    for (ev, f) in list {
        if ev != *e {
            kept.push((ev, f));
        } else if let Some(g) = f.upgrade() {
            // No borrow is held while it runs (it may close its own screen).
            g(e);
            kept.push((ev, f));
        }
    }
    LISTENERS.with(|l| {
        let mut cur = l.borrow_mut();
        kept.append(&mut cur);
        *cur = kept;
    });
}
