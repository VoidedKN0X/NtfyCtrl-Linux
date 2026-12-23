// SPDX-License-Identifier: GPL-3.0-only
//! When the apps' background checks run, on one timer for all of them.
//!
//! Interval checks are aligned to the clock (15 min checks at :00, :15, …) and go together: when the
//! phone is awake for one, those due within the next minute go along. A daily check stands for a
//! time you chose (a reminder at 19:00), so it has rules of its own:
//! - never early, not even by a second: the app would find nothing due, and the next one is tomorrow;
//! - once per local day, also when this service restarts (kept in the state file);
//! - late is fine: after sleep, a clock change or login it still runs, and the app decides whether it
//!   is of any use;
//! - when the app can't be started, again a minute later (three times at most).
//!
//! The logic is plain functions of (now, seconds this service has run); `spawn` is the loop round it.

use std::sync::Arc;

use ntfyctrl_common as common;
use serde::{Deserialize, Serialize};
use tokio::io::unix::AsyncFd;

use crate::core::{Inner, Shared};
use crate::log;

/// The day a daily check last ran for, and the time of day it had then (another time is another check).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Done {
    pub day: i64,
    pub at_min: u32,
}

/// When a check runs next, for the plan it was worked out from.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub at: i64,
    /// The plan: a changed time or interval plans the check again.
    when: When,
    /// Not at its own time: catching up after login, or trying again.
    extra: bool,
    tries: u8,
    /// When it last ran (seconds since this service started).
    last: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    /// Every so many minutes.
    Every(u32),
    /// At this many minutes after local midnight.
    Daily(u32),
}

/// One check this service runs for an app.
struct Plan {
    app: String,
    kind: String,
    when: When,
    first_after_s: u32,
    /// When the app wrote its registration.
    updated: i64,
}

/// A check to run now.
#[derive(Debug, PartialEq)]
pub struct Due {
    pub app: String,
    pub kind: String,
    /// For a daily check: what to write down once the app has it.
    pub done: Option<Done>,
}

/// How long after login apps still get their first check.
const LOGIN_S: i64 = 600;
/// Interval checks this close together go in one wake-up.
const TOGETHER_S: i64 = 60;
/// After login, a daily check of the day before is still worth a try this long.
const YESTERDAY_S: i64 = 3 * 3600;
const RETRY_S: i64 = 60;
const TRIES: u8 = 3;

fn plans(i: &Inner) -> Vec<Plan> {
    let mut out = vec![];
    for a in i.apps.values() {
        let mut add = |kind: &str, when: When, first_after_s: u32| out.push(Plan { app: a.app_id.clone(), kind: kind.to_string(), when, first_after_s, updated: a.updated });
        if a.check_every_min > 0 {
            add("", When::Every(a.check_every_min), a.first_check_after_s);
        }
        for x in a.extra_checks.iter().filter(|x| !x.kind.is_empty()) {
            match (x.every_min, x.daily_at_min) {
                (0, Some(m)) if m < 1440 => add(&x.kind, When::Daily(m), x.first_check_after_s),
                (0, _) => {}
                (every, _) => add(&x.kind, When::Every(every), x.first_check_after_s),
            }
        }
    }
    out
}

fn done_key(app: &str, kind: &str) -> String {
    format!("{app} {kind}")
}

// ---------------------------------------------------------------- the clock

/// The next aligned time after `now` for an interval of `min` minutes.
fn next_aligned(now: i64, min: u32) -> i64 {
    let step = (min.max(1) as i64) * 60;
    (now / step + 1) * step
}

// musl's time_t is 64-bit on the phone already (libc marks the alias deprecated for that change).
#[allow(deprecated)]
fn local(t: i64) -> Option<libc::tm> {
    let t: libc::time_t = t as libc::time_t;
    // SAFETY: localtime_r with valid pointers to locals.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        (!libc::localtime_r(&t, &mut tm).is_null()).then_some(tm)
    }
}

/// The local day `t` is in, as days since 1 January 1970.
fn day_of(t: i64) -> i64 {
    let Some(tm) = local(t) else { return t.div_euclid(86_400) };
    // Days from the civil date (Howard Hinnant's algorithm).
    let (y, m, d) = (tm.tm_year as i64 + 1900, tm.tm_mon as i64 + 1, tm.tm_mday as i64);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// When the local clock shows `at_min` minutes after midnight on `day`. The night the clocks go
/// forward, a time in the hour that doesn't exist is an hour later; the night they go back, an hour
/// that comes twice counts the first time.
#[allow(deprecated)]
fn at_on(day: i64, at_min: u32) -> i64 {
    // SAFETY: mktime with a valid pointer to a local; it brings day 1 + n of January 1970 in order.
    let t = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = 70;
        tm.tm_mday = (1 + day) as i32;
        tm.tm_hour = (at_min / 60) as i32;
        tm.tm_min = (at_min % 60) as i32;
        tm.tm_isdst = -1;
        libc::mktime(&mut tm) as i64
    };
    let shows = |t: i64| local(t).map(|tm| (tm.tm_hour * 60 + tm.tm_min) as u32);
    match shows(t) {
        Some(m) if m < at_min => t + 3600,
        Some(m) if m == at_min && shows(t - 3600) == Some(at_min) => t - 3600,
        _ => t,
    }
}

/// The next time after `now` for a daily check that last ran for `done`.
fn next_daily(now: i64, at_min: u32, done: Option<Done>) -> i64 {
    let today = day_of(now);
    for day in today..today + 4 {
        let at = at_on(day, at_min);
        if at <= now {
            continue;
        }
        // Done already, though its time is still to come: the clock was set back a little. (More than
        // two hours before a later day it was simply wrong: rather once too often than not at all.)
        let had = done.is_some_and(|d| d.at_min == at_min && d.day == day);
        if had && (day == today || at - now <= 2 * 3600) {
            continue;
        }
        return at;
    }
    now + 86_400
}

/// The day whose time came last, and when that was.
fn last_daily(now: i64, at_min: u32) -> (i64, i64) {
    let today = day_of(now);
    let at = at_on(today, at_min);
    if at <= now { (today, at) } else { (today - 1, at_on(today - 1, at_min)) }
}

/// Whether, just after login, a daily check that should have run is still worth running.
fn missed(now: i64, at_min: u32, done: Option<Done>) -> bool {
    let (day, at) = last_daily(now, at_min);
    // A day further on than tomorrow was written while the clock was wrong.
    let had = done.is_some_and(|d| d.at_min == at_min && (day..=day + 1).contains(&d.day));
    !had && (day == day_of(now) || now - at < YESTERDAY_S)
}

// ---------------------------------------------------------------- the plan

/// Brings the planned times in line with what the apps ask for and with the clock. `up`: seconds
/// this service has run.
fn refresh(i: &mut Inner, now: i64, up: i64) {
    let plans = plans(i);
    let Inner { app_rt, daily_done, .. } = i;
    for (id, r) in app_rt.iter_mut() {
        r.next.retain(|kind, _| plans.iter().any(|p| &p.app == id && &p.kind == kind));
    }
    for p in plans {
        let Some(r) = app_rt.get_mut(&p.app) else { continue };
        let done = daily_done.get(&done_key(&p.app, &p.kind)).copied();
        let regular = match p.when {
            When::Every(m) => next_aligned(now, m),
            When::Daily(m) => next_daily(now, m, done),
        };
        match r.next.get_mut(&p.kind) {
            Some(s) if s.when == p.when => {
                if s.at <= now {
                    continue;
                }
                // Still to come: the clock or the time zone may have changed under it.
                match p.when {
                    _ if s.extra && s.at - now <= LOGIN_S => {}
                    When::Every(m) if s.at - now <= m as i64 * 60 => {}
                    _ => {
                        s.at = regular;
                        s.extra = false;
                    }
                }
            }
            old => {
                let mut slot = Slot { at: regular, when: p.when, extra: false, tries: 0, last: None };
                // The first check after login; a daily one only when it was missed (not when its time
                // was chosen just now). A changed plan simply goes on from here.
                if old.is_none() && p.first_after_s > 0 && up < LOGIN_S {
                    let first = now + (p.first_after_s as i64 - up).max(0);
                    let wanted = match p.when {
                        When::Every(_) => true,
                        When::Daily(m) => first < regular && p.updated <= now - up && missed(now, m, done),
                    };
                    if wanted {
                        slot.at = first;
                        slot.extra = true;
                    }
                }
                r.next.insert(p.kind, slot);
            }
        }
    }
}

/// The checks to run now; each gets its next time.
pub fn step(i: &mut Inner, now: i64, up: i64) -> Vec<Due> {
    refresh(i, now, up);
    if next_time(i).is_none_or(|t| t > now) {
        return vec![];
    }
    let mut due = vec![];
    for (app, r) in i.app_rt.iter_mut() {
        for (kind, s) in r.next.iter_mut() {
            match s.when {
                When::Every(m) if s.at <= now + TOGETHER_S => {
                    s.at = next_aligned(now + TOGETHER_S, m);
                    s.extra = false;
                    // However the plan turned out, a check runs at most every 30 seconds.
                    if s.last.is_none_or(|l| up - l >= 30) {
                        s.last = Some(up);
                        due.push(Due { app: app.clone(), kind: kind.clone(), done: None });
                    }
                }
                When::Daily(m) if s.at <= now => {
                    let done = Done { day: last_daily(now, m).0, at_min: m };
                    s.at = next_daily(now, m, Some(done));
                    s.extra = false;
                    s.last = Some(up);
                    due.push(Due { app: app.clone(), kind: kind.clone(), done: Some(done) });
                }
                _ => {}
            }
        }
    }
    due
}

/// The next time anything is due.
pub fn next_time(i: &Inner) -> Option<i64> {
    i.app_rt.values().flat_map(|r| r.next.values().map(|s| s.at)).min()
}

/// The app has the daily check, or couldn't be woken: then it's tried again.
fn finished(i: &mut Inner, d: &Due, ok: bool, now: i64) {
    let Some(done) = d.done else { return };
    let slot = i.app_rt.get_mut(&d.app).and_then(|r| r.next.get_mut(&d.kind)).filter(|s| s.when == When::Daily(done.at_min));
    if ok {
        if let Some(s) = slot {
            s.tries = 0;
        }
        let today = day_of(now);
        // Other checks' days are only worth keeping while they can still matter.
        i.daily_done.retain(|_, x| (x.day - today).abs() <= 7);
        i.daily_done.insert(done_key(&d.app, &d.kind), done);
        i.progress_dirty = true;
    } else if let Some(s) = slot {
        s.tries += 1;
        if s.tries <= TRIES && s.at > now + RETRY_S {
            s.at = now + RETRY_S;
            s.extra = true;
        } else {
            s.tries = 0;
        }
    }
}

// ---------------------------------------------------------------- the timer

/// A timer on the wall clock: it goes off at the time itself, also when that came while the phone
/// slept, and as soon as somebody sets the clock.
struct WallTimer(AsyncFd<std::os::fd::OwnedFd>);

impl WallTimer {
    fn new() -> Option<WallTimer> {
        use std::os::fd::FromRawFd;
        // SAFETY: a new descriptor, owned by the AsyncFd alone and open while registered.
        unsafe {
            let fd = libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_NONBLOCK | libc::TFD_CLOEXEC);
            if fd < 0 {
                return None;
            }
            AsyncFd::register(std::os::fd::OwnedFd::from_raw_fd(fd)).ok().map(WallTimer)
        }
    }

    async fn until(&self, at: i64) {
        use std::os::fd::AsRawFd;
        let fd = self.0.get_ref().as_raw_fd();
        // SAFETY: plain system calls on our own descriptor, with valid pointers to locals.
        unsafe {
            let mut spec: libc::itimerspec = std::mem::zeroed();
            spec.it_value.tv_sec = at as _;
            libc::timerfd_settime(fd, libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET, &spec, std::ptr::null_mut());
        }
        loop {
            let Ok(mut guard) = self.0.readable().await else { return std::future::pending().await };
            let mut n = [0u8; 8];
            // SAFETY: as above.
            let r = unsafe { libc::read(fd, n.as_mut_ptr().cast(), n.len()) };
            // Gone off, or (ECANCELED) the clock was set.
            if r > 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::ECANCELED) {
                return;
            }
            guard.clear_ready();
        }
    }
}

/// The phone's time zone changed (/etc/localtime): the C library only reads it again when TZ changes.
pub fn time_zone_changed(sh: &Shared) {
    const A: &str = "/etc/localtime";
    const B: &str = ":/etc/localtime";
    let next = match std::env::var("TZ") {
        Err(_) => B,
        Ok(v) if v == B => A,
        Ok(v) if v == A => B,
        // Chosen for this service: leave it.
        Ok(_) => return,
    };
    // SAFETY: the runtime is single-threaded; its few helper threads only wait for children and names.
    unsafe { std::env::set_var("TZ", next) };
    log::debug("the time zone changed");
    sh.resched.notify_one();
}

pub fn spawn(sh: &Arc<Shared>) {
    let sh = sh.clone();
    tokio::spawn(async move {
        let started = tokio::time::Instant::now();
        let timer = WallTimer::new();
        loop {
            let now = common::now();
            for d in sh.with(|i| step(i, now, started.elapsed().as_secs() as i64)) {
                log::debug(&format!("background check for {} {}", d.app, d.kind));
                let sh = sh.clone();
                tokio::spawn(async move {
                    let payload = if d.kind.is_empty() { serde_json::json!({ "trigger": "check" }) } else { serde_json::json!({ "trigger": "check", "kind": d.kind }) };
                    let ok = crate::apps::wake_and_wait(&sh, &d.app, payload.to_string()).await;
                    sh.with(|i| finished(i, &d, ok, common::now()));
                    sh.save_progress();
                    if !ok {
                        sh.resched.notify_one();
                    }
                });
            }
            // Never less than a second: whatever goes wrong in the plan, no busy loop.
            let next = sh.with(|i| next_time(i)).unwrap_or(now + 86_400).max(now + 1);
            tokio::select! {
                _ = async { match &timer {
                    Some(t) => t.until(next).await,
                    None => tokio::time::sleep(std::time::Duration::from_secs((next - now).min(900) as u64)).await,
                } } => {}
                _ = sh.resched.notified() => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::{AppReg, ExtraCheck};

    const APP: &str = "com.example.Bins";
    /// Wednesday 23 December 2026, 00:00 in Brussels.
    const MIDNIGHT: i64 = 1_797_980_400;
    const DAY: i64 = 86_400;
    const EVENING: u32 = 19 * 60;

    fn hm(h: i64, m: i64, s: i64) -> i64 {
        MIDNIGHT + h * 3600 + m * 60 + s
    }

    /// Central European time for every test that looks at the clock.
    fn brussels() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // SAFETY: once, before any of these tests reads the clock.
            unsafe { std::env::set_var("TZ", "CET-1CEST,M3.5.0,M10.5.0/3") };
        });
        assert_eq!(local(MIDNIGHT).map(|t| (t.tm_mday, t.tm_hour, t.tm_wday)), Some((23, 0, 3)));
    }

    fn inner(at_min: u32, every: u32) -> Inner {
        brussels();
        let mut i = Inner::default();
        let reg = AppReg {
            app_id: APP.into(),
            check_every_min: every,
            first_check_after_s: if every > 0 { 30 } else { 0 },
            extra_checks: vec![ExtraCheck { kind: "evening".into(), every_min: 0, first_check_after_s: 60, daily_at_min: Some(at_min) }],
            ..Default::default()
        };
        i.apps.insert(APP.into(), reg);
        i.app_rt.insert(APP.into(), Default::default());
        i
    }

    /// Lives through `from..to` as the loop does: woken at each planned time and at `also`; gives the
    /// times the daily check ran.
    fn live(i: &mut Inner, from: i64, to: i64, up: i64, also: &[i64]) -> Vec<i64> {
        let (mut now, mut ran) = (from, vec![]);
        while now < to {
            for d in step(i, now, up + now - from) {
                if d.kind == "evening" {
                    ran.push(now);
                }
                finished(i, &d, true, now);
            }
            let next = next_time(i).unwrap_or(to).max(now + 1);
            now = also.iter().copied().filter(|a| *a > now).fold(next, i64::min);
        }
        ran
    }

    #[test]
    fn at_its_time_once_a_day() {
        let mut i = inner(EVENING, 0);
        let ran = live(&mut i, hm(8, 0, 0), hm(8, 0, 0) + 3 * DAY, 1000, &[]);
        assert_eq!(ran, [hm(19, 0, 0), hm(19, 0, 0) + DAY, hm(19, 0, 0) + 2 * DAY]);
    }

    #[test]
    fn not_before_and_not_again_after() {
        // Woken (a push, a changed file) in every second around it: only the second itself counts.
        let mut i = inner(EVENING, 0);
        let all: Vec<i64> = (hm(18, 58, 0)..hm(19, 2, 0)).collect();
        assert_eq!(live(&mut i, hm(18, 58, 0), hm(19, 2, 0), 1000, &all), [hm(19, 0, 0)]);
        assert_eq!(next_time(&i), Some(hm(19, 0, 0) + DAY));
        // Just before, on it, just after.
        for (at, want) in [(hm(18, 59, 59), false), (hm(19, 0, 0), true), (hm(19, 0, 1), true)] {
            let mut i = inner(EVENING, 0);
            step(&mut i, hm(12, 0, 0), 1000);
            assert_eq!(!step(&mut i, at, 26_000).is_empty(), want, "{}", at - hm(19, 0, 0));
        }
    }

    #[test]
    fn other_checks_dont_pull_it_along() {
        // An interval check half a minute before used to take it along (and then it was "tomorrow").
        let mut i = inner(EVENING, 15);
        let ran = live(&mut i, hm(18, 0, 0), hm(20, 0, 0), 1000, &[hm(18, 59, 10), hm(18, 59, 40)]);
        assert_eq!(ran, [hm(19, 0, 0)]);
        // 19:07, between two quarters.
        let mut i = inner(19 * 60 + 1, 15);
        assert_eq!(live(&mut i, hm(18, 0, 0), hm(20, 0, 0), 1000, &[]), [hm(19, 1, 0)]);
        // Interval checks still go together.
        i.apps.get_mut(APP).unwrap().extra_checks = vec![ExtraCheck { kind: "a".into(), every_min: 7, ..Default::default() }];
        step(&mut i, hm(13, 59, 0), 90_000);
        let n = step(&mut i, hm(14, 0, 0), 90_060);
        assert_eq!(n.len(), 1);
    }

    #[test]
    fn right_after_login() {
        // Whenever the phone starts around the time, it runs once and not before it.
        for start in (hm(18, 45, 0)..hm(19, 0, 0)).step_by(7) {
            let mut i = inner(EVENING, 15);
            assert_eq!(live(&mut i, start, hm(23, 0, 0), 0, &[]), [hm(19, 0, 0)], "started {} s before", hm(19, 0, 0) - start);
        }
        // Started later: caught up a minute after login, that evening only.
        for start in [hm(19, 0, 1), hm(19, 5, 0), hm(23, 30, 0)] {
            let mut i = inner(EVENING, 0);
            assert_eq!(live(&mut i, start, start + 20 * 3600 - (start - hm(19, 0, 0)), 0, &[]), [start + 60]);
        }
        // In the night: 23:50's is still caught up at 00:05, 19:00's isn't.
        let mut i = inner(23 * 60 + 50, 0);
        assert_eq!(live(&mut i, hm(24, 5, 0), hm(30, 0, 0), 0, &[]), [hm(24, 6, 0)]);
        let mut i = inner(EVENING, 0);
        assert_eq!(live(&mut i, hm(24, 5, 0), hm(30, 0, 0), 0, &[]), [0i64; 0]);
        // Midnight itself.
        let mut i = inner(0, 0);
        assert_eq!(live(&mut i, hm(23, 59, 30), hm(47, 0, 0), 0, &[]), [hm(24, 0, 0)]);
    }

    #[test]
    fn a_restart_doesnt_repeat_it() {
        let mut i = inner(EVENING, 0);
        assert_eq!(live(&mut i, hm(18, 0, 0), hm(19, 0, 30), 1000, &[]).len(), 1);
        let kept = i.daily_done.clone();
        assert_eq!(serde_json::from_str::<std::collections::BTreeMap<String, Done>>(&serde_json::to_string(&kept).unwrap()).unwrap(), kept);
        let mut i = inner(EVENING, 0);
        i.daily_done = kept.clone();
        assert_eq!(live(&mut i, hm(19, 1, 0), hm(42, 0, 0), 0, &[]), [0i64; 0]);
        // The day after it does run, also when the phone was off at its time.
        let mut i = inner(EVENING, 0);
        i.daily_done = kept;
        assert_eq!(live(&mut i, hm(43, 30, 0), hm(47, 0, 0), 0, &[]), [hm(43, 31, 0)]);
    }

    #[test]
    fn after_sleep() {
        // Asleep from 18:30 to 21:00: at once when it wakes, and the next evening on time.
        let mut i = inner(EVENING, 15);
        assert_eq!(live(&mut i, hm(18, 0, 0), hm(18, 30, 0), 1000, &[]), [0i64; 0]);
        assert_eq!(live(&mut i, hm(21, 0, 0), hm(44, 0, 0), 3000, &[]), [hm(21, 0, 0), hm(43, 0, 0)]);
        // Three days asleep: once, not three times.
        let mut i = inner(EVENING, 0);
        step(&mut i, hm(18, 0, 0), 1000);
        assert_eq!(live(&mut i, hm(20, 0, 0) + 3 * DAY, hm(23, 0, 0) + 3 * DAY, 2000, &[]), [hm(20, 0, 0) + 3 * DAY]);
    }

    #[test]
    fn the_clock_is_set() {
        // Forward past it: late rather than never. (The timer goes off when the clock is set.)
        let mut i = inner(EVENING, 0);
        step(&mut i, hm(12, 0, 0), 1000);
        assert_eq!(live(&mut i, hm(19, 20, 0), hm(42, 0, 0), 1001, &[]), [hm(19, 20, 0)]);
        // Forward, but not that far: at its time.
        let mut i = inner(EVENING, 0);
        step(&mut i, hm(12, 0, 0), 1000);
        assert_eq!(live(&mut i, hm(18, 59, 0), hm(42, 0, 0), 1001, &[]), [hm(19, 0, 0)]);
        // Back a little after it ran: not again that day.
        let mut i = inner(EVENING, 15);
        assert_eq!(live(&mut i, hm(18, 0, 0), hm(19, 0, 5), 1000, &[]).len(), 1);
        assert_eq!(live(&mut i, hm(18, 59, 0), hm(44, 0, 0), 5000, &[]), [hm(43, 0, 0)]);
        // The same across midnight.
        let mut i = inner(1, 0);
        assert_eq!(live(&mut i, hm(23, 0, 0), hm(24, 1, 5), 1000, &[]), [hm(24, 1, 0)]);
        assert_eq!(live(&mut i, hm(23, 58, 0), hm(48, 30, 0), 9000, &[]), [hm(48, 1, 0)]);
        // The clock was days ahead, and is put right: every real evening still has its reminder.
        let mut i = inner(EVENING, 15);
        live(&mut i, hm(18, 0, 0) + 2 * DAY, hm(20, 0, 0) + 2 * DAY, 1000, &[]);
        assert_eq!(live(&mut i, hm(12, 0, 0), hm(12, 0, 0) + 4 * DAY, 9000, &[]).len(), 4);
        // A phone that starts in 1970 until the network tells the time.
        let mut i = inner(EVENING, 15);
        step(&mut i, 100, 0);
        assert_eq!(live(&mut i, hm(18, 59, 30), hm(42, 0, 0), 8, &[]).last(), Some(&hm(19, 0, 0)));
        // Interval checks go on after the clock went back.
        assert!(next_time(&i).unwrap() - hm(42, 0, 0) <= 900);
        step(&mut i, hm(1, 0, 0), 99_999);
        assert_eq!(i.app_rt[APP].next[""].at, hm(1, 15, 0));
    }

    #[test]
    fn daylight_saving() {
        brussels();
        // Sunday 28 March 2027: 02:00 becomes 03:00; the day before and after are ordinary.
        let sat = 1_806_102_000; // 27 March, 00:00
        assert_eq!(local(sat).map(|t| (t.tm_mday, t.tm_mon, t.tm_hour)), Some((27, 2, 0)));
        let shown = |t: i64| local(t).map(|t| (t.tm_mday, t.tm_hour, t.tm_min)).unwrap();
        for (min, want) in [(EVENING, vec![(27, 19, 0), (28, 19, 0), (29, 19, 0)]), (150, vec![(27, 2, 30), (28, 3, 30), (29, 2, 30)]), (180, vec![(27, 3, 0), (28, 3, 0), (29, 3, 0)])] {
            let mut i = inner(min, 0);
            let ran = live(&mut i, sat, sat + 3 * DAY - 3600, 1000, &[]);
            assert_eq!(ran.into_iter().map(shown).collect::<Vec<_>>(), want);
        }
        // Sunday 31 October 2027: 03:00 becomes 02:00; half past two comes twice, the reminder once.
        let sat = 1_824_847_200; // 30 October, 00:00
        assert_eq!(local(sat).map(|t| (t.tm_mday, t.tm_mon, t.tm_hour)), Some((30, 9, 0)));
        for (min, want) in [(EVENING, vec![(30, 19, 0), (31, 19, 0), (1, 19, 0)]), (150, vec![(30, 2, 30), (31, 2, 30), (1, 2, 30)])] {
            let mut i = inner(min, 0);
            let every: Vec<i64> = (0..73 * 60).map(|m| sat + m * 60).collect();
            let ran = live(&mut i, sat, sat + 3 * DAY + 3600, 1000, &every);
            assert_eq!(ran.into_iter().map(shown).collect::<Vec<_>>(), want);
        }
        assert_eq!(at_on(day_of(sat) + 1, 150), sat + DAY + 150 * 60);
    }

    #[test]
    fn another_time_chosen() {
        let mut i = inner(EVENING, 0);
        assert_eq!(live(&mut i, hm(18, 0, 0), hm(19, 5, 0), 0, &[]).len(), 1);
        // 19:10 the same evening: that is another reminder.
        i.apps.get_mut(APP).unwrap().extra_checks[0].daily_at_min = Some(19 * 60 + 10);
        assert_eq!(live(&mut i, hm(19, 5, 0), hm(42, 0, 0), 3900, &[]), [hm(19, 10, 0)]);
        // Chosen just after login, for a time that has passed: tomorrow.
        let mut i = inner(EVENING, 0);
        i.apps.get_mut(APP).unwrap().updated = hm(20, 3, 0);
        assert_eq!(live(&mut i, hm(20, 3, 0), hm(42, 0, 0), 180, &[]), [0i64; 0]);
        // A time that doesn't exist, or none: no check.
        i.apps.get_mut(APP).unwrap().extra_checks[0].daily_at_min = Some(1440);
        assert_eq!((step(&mut i, hm(42, 0, 0), 99_999), next_time(&i)), (vec![], None));
    }

    #[test]
    fn an_app_that_doesnt_start_is_tried_again() {
        let mut i = inner(EVENING, 0);
        step(&mut i, hm(18, 0, 0), 1000);
        let mut ran = vec![];
        let mut now = hm(19, 0, 0);
        while now < hm(20, 0, 0) {
            for d in step(&mut i, now, now - hm(18, 0, 0)) {
                ran.push(now - hm(19, 0, 0));
                finished(&mut i, &d, false, now + 25);
            }
            now = next_time(&i).unwrap().max(now + 1);
        }
        assert_eq!(ran, [0, 85, 170, 255]);
        assert_eq!(next_time(&i), Some(hm(19, 0, 0) + DAY));
        // The second try works: done for the day.
        let mut i = inner(EVENING, 0);
        step(&mut i, hm(18, 0, 0), 1000);
        let d = step(&mut i, hm(19, 0, 0), 4600).remove(0);
        finished(&mut i, &d, false, hm(19, 0, 25));
        assert_eq!(live(&mut i, hm(19, 0, 26), hm(42, 0, 0), 4626, &[]), [hm(19, 1, 25)]);
    }

    #[test]
    fn only_apps_that_ask_get_checks() {
        let mut i = Inner::default();
        i.apps.insert("com.example.Quiet".into(), AppReg { app_id: "com.example.Quiet".into(), ..Default::default() });
        i.apps.insert("com.example.Busy".into(), AppReg { app_id: "com.example.Busy".into(), check_every_min: 15, ..Default::default() });
        let p = plans(&i);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].app.as_str(), p[0].when), ("com.example.Busy", When::Every(15)));
    }

    #[test]
    fn aligned() {
        assert_eq!(next_aligned(0, 15), 900);
        assert_eq!(next_aligned(899, 15), 900);
        assert_eq!(next_aligned(900, 15), 1800);
        assert_eq!(next_aligned(3599, 60), 3600);
    }

    #[test]
    fn the_timer_goes_off_at_its_time() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let t = WallTimer::new().unwrap();
            for _ in 0..2 {
                let at = common::now() + 1;
                t.until(at).await;
                assert!((at..=at + 1).contains(&common::now()));
            }
            // A time in the past: at once.
            tokio::time::timeout(std::time::Duration::from_millis(500), t.until(common::now() - 60)).await.unwrap();
        });
    }
}
