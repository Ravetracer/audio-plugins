//! The patterns. Each is a [`Snapshot`]: everything musical. The one that plays is what the
//! parameters and [`Shared`](crate::shared::Shared) hold at the moment, so whatever is
//! changed belongs to it; its place in the bank is filled when another takes over.
//!
//! Both the audio thread and the editor change patterns, always under the bank's lock,
//! which comes before those of the layout and the painting. The audio thread waits for none
//! of them and allocates nothing: every place always holds a snapshot of full size.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use aura::prelude::*;
use harpulse_engine::patterns::{MOST_BARS, PATTERNS, Then, Turn};
use harpulse_engine::tables::{note_name, parse_note};

use crate::params::{PluginParams, id, infos, is_session};
use crate::shared::{PresetInfo, Snapshot};
use crate::state::{apply, snapshot};

/// A pattern by itself, `what` being nothing if it is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slot {
    pub what: Option<Snapshot>,
    pub turn: Turn,
}

/// All of them, and how they follow each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    pub slots: Vec<Slot>,
    pub current: usize,
    pub advance: bool,
    pub start_over: bool,
}

/// Something to come back to.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    One(usize, Slot),
    All(Box<Bank>),
    /// With all that is the project's.
    Project(Box<Project>),
}

impl Step {
    /// How things are now where `self` was.
    pub fn now(&self, p: &PluginParams) -> Self {
        match self {
            Self::One(n, _) => Self::One(*n, get(p, *n)),
            Self::All(_) => Self::All(Box::new(all(p))),
            Self::Project(_) => project(p),
        }
    }

    pub fn go_back(&self, p: &PluginParams) {
        match self {
            Self::One(n, s) => put(p, *n, s),
            Self::All(b) => put_all(p, b),
            Self::Project(b) => put_project(p, b),
        }
    }
}

/// The patterns, and what belongs to none of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    bank: Bank,
    session: Vec<(u32, f64)>,
    notes: [u8; PATTERNS],
    /// The preset it came from.
    preset: Option<PresetInfo>,
}

/// *Bypass* is not among them: nobody expects a note to come out of a new start.
fn of_project() -> impl Iterator<Item = &'static ParamInfo> {
    infos().iter().filter(|i| is_session(i.id) && !matches!(i.id, id::PATTERN | id::REVISION | id::BYPASS))
}

pub fn project(p: &PluginParams) -> Step {
    Step::Project(Box::new(Project {
        bank: all(p),
        session: of_project().filter_map(|i| Some((i.id, p.get_plain(i.id)?))).collect(),
        notes: std::array::from_fn(|n| p.shared.notes[n].load(Relaxed)),
        preset: p.shared.doc().preset.clone(),
    }))
}

fn put_project(p: &PluginParams, b: &Project) {
    put_all(p, &b.bank);
    p.shared.mark(b.bank.current);
    for (id, v) in &b.session {
        p.set_plain(*id, *v);
    }
    for (slot, n) in p.shared.notes.iter().zip(b.notes) {
        slot.store(n, Relaxed);
    }
    p.shared.learn_note.store(0, Relaxed);
    p.shared.doc().preset.clone_from(&b.preset);
}

/// Everything as in a new instance: one pattern, and nothing in it but defaults.
pub fn init(p: &PluginParams) {
    let mut slots = vec![Slot::default(); PATTERNS];
    slots[0] = Slot { what: Some(crate::state::default_snapshot()), turn: Turn { used: true, ..Turn::default() } };
    put_project(
        p,
        &Project {
            bank: Bank { slots, current: 0, advance: false, start_over: false },
            session: of_project().map(|i| (i.id, i.default_plain)).collect(),
            notes: [0; PATTERNS],
            preset: None,
        },
    );
}

/// The pattern that plays, as it is.
pub fn here(p: &PluginParams) -> Step {
    at(p, p.shared.current())
}

pub fn at(p: &PluginParams, n: usize) -> Step {
    Step::One(n, get(p, n))
}

fn lock(p: &PluginParams) -> MutexGuard<'_, Vec<Snapshot>> {
    p.shared.bank.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn get(p: &PluginParams, n: usize) -> Slot {
    let bank = lock(p);
    let turn = p.shared.turn(n);
    let what = if n == p.shared.current() { Some(snapshot(p)) } else { turn.used.then(|| bank[n].clone()) };
    Slot { what, turn: Turn { used: true, ..turn } }
}

/// Puts something else into a pattern. The one that plays only becomes empty if there is
/// another to go to.
pub fn put(p: &PluginParams, n: usize, s: &Slot) {
    let mut bank = lock(p);
    let shared = &p.shared;
    let current = shared.current();
    match &s.what {
        Some(what) => {
            if n == current {
                apply(p, what);
            } else {
                bank[n].clone_from(what);
            }
            shared.set_turn(n, Turn { used: true, ..s.turn });
        }
        None => {
            if n == current {
                let Some(to) = (0..PATTERNS).filter(|i| *i != n && shared.turn(*i).used).min_by_key(|i| i.abs_diff(n))
                else {
                    return;
                };
                apply(p, &bank[to]);
                arrived(p, to);
            }
            shared.set_turn(n, Turn { used: false, ..s.turn });
        }
    }
}

pub fn all(p: &PluginParams) -> Bank {
    Bank {
        slots: (0..PATTERNS).map(|n| if p.shared.turn(n).used { get(p, n) } else { Slot::default() }).collect(),
        current: p.shared.current(),
        advance: p.advance.value(),
        start_over: p.start_over.value(),
    }
}

pub fn put_all(p: &PluginParams, b: &Bank) {
    let mut bank = lock(p);
    for (n, s) in b.slots.iter().enumerate().take(PATTERNS) {
        if let Some(what) = &s.what {
            bank[n].clone_from(what);
        }
        p.shared.set_turn(n, Turn { used: s.what.is_some() || n == b.current, ..s.turn });
    }
    apply(p, &bank[b.current]);
    arrived(p, b.current);
    p.set_plain(id::ADVANCE, f64::from(u8::from(b.advance)));
    p.set_plain(id::START_OVER, f64::from(u8::from(b.start_over)));
}

fn arrived(p: &PluginParams, n: usize) {
    p.shared.set_current(n);
    #[allow(clippy::cast_precision_loss)]
    p.set_plain(id::PATTERN, (n + 1) as f64);
}

/// Goes to a pattern at once; an empty one becomes a copy of the one that played. Not for
/// the audio thread.
pub fn go(p: &PluginParams, n: usize) {
    let mut bank = lock(p);
    let current = p.shared.current();
    if n == current {
        return;
    }
    let now = snapshot(p);
    let turn = p.shared.turn(n);
    if turn.used {
        apply(p, &bank[n]);
    } else {
        p.shared.set_turn(n, Turn { used: true, ..p.shared.turn(current) });
    }
    bank[current] = now;
    arrived(p, n);
}

/// Fills an empty pattern with a copy of the one that plays, without going there.
pub fn copy_here(p: &PluginParams, n: usize) {
    if !p.shared.turn(n).used {
        let now = get(p, p.shared.current());
        put(p, n, &now);
    }
}

/// The audio thread's [`go`]: `then` is told what plays from now on. Nothing happens, and
/// the answer is no, if someone else is at it.
pub fn change(p: &PluginParams, n: usize, then: impl FnOnce(&Snapshot)) -> bool {
    let shared = &p.shared;
    let Some(mut bank) = patient(&shared.bank) else { return false };
    let (Some(mut layout), Some(mut board)) = (patient(&shared.layout), patient(&shared.board)) else { return false };
    let Some(mut sketch) = patient(&shared.sketch) else { return false };
    let Some(mut hoops) = patient(&shared.hoops) else { return false };
    let from = shared.current();
    if n != from {
        let s = &mut bank[from];
        for (id, v) in &mut s.values {
            *v = p.get_plain(*id).unwrap_or(*v);
        }
        s.enabled = shared.enabled();
        s.scale = shared.custom_scale();
        for (b, pool) in s.pools.iter_mut().enumerate() {
            *pool = shared.octave_pool(b);
        }
        s.mode = shared.mode();
        s.style = shared.style();
        s.snow_seed = shared.snow_seed();
        s.water_seed = shared.water_seed();
        s.shape_seed = shared.shape_seed();
        *s.sketch = *sketch;
        s.hoops = *hoops;
        *s.layout = *layout;
        s.board = *board;
    }
    let s = &bank[n];
    crate::state::apply_plain(p, s);
    if *layout != *s.layout {
        *layout = *s.layout;
        shared.layout_serial.fetch_add(1, Relaxed);
        shared.select(0);
    }
    if *sketch != *s.sketch {
        *sketch = *s.sketch;
        shared.sketch_serial.fetch_add(1, Relaxed);
        shared.pick_zone(None);
    }
    if *hoops != s.hoops {
        *hoops = s.hoops;
        shared.hoops_serial.fetch_add(1, Relaxed);
        shared.pick_hoop(None);
    }
    if *board != s.board {
        *board = s.board;
        shared.board_serial.fetch_add(1, Relaxed);
    }
    if n != from {
        arrived(p, n);
    }
    then(s);
    true
}

/// Everyone holds these locks for as long as it takes to copy a few kilobytes.
fn patient<T>(m: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    for _ in 0..2000 {
        if let Ok(g) = m.try_lock() {
            return Some(g);
        }
        std::hint::spin_loop();
    }
    None
}

pub fn letter(n: usize) -> String {
    char::from(b'A' + u8::try_from(n.min(25)).unwrap_or(0)).to_string()
}

pub fn parse_letter(t: &str) -> Option<usize> {
    let t = t.trim();
    let by_name = t.bytes().next().filter(|_| t.len() == 1).map(|b| usize::from(b.to_ascii_uppercase()));
    let n = by_name.and_then(|b| b.checked_sub(usize::from(b'A'))).or_else(|| t.parse::<usize>().ok()?.checked_sub(1));
    n.filter(|n| *n < PATTERNS)
}

// ---- how a pattern goes on -----------------------------------------------

/// Settings of the pattern that is marked. The editor treats them like parameters; no host
/// ever sees them.
pub mod prop {
    pub const BARS: u32 = 1900;
    pub const THEN: u32 = 1901;
    pub const NOTE: u32 = 1902;
}

const THENS: [&str; 4] = ["The next one", "The first one", "Any other one", "It stays"];

pub fn is_ours(id: u32) -> bool {
    (prop::BARS..=prop::NOTE).contains(&id)
}

pub fn info(id: u32) -> Option<&'static ParamInfo> {
    static ALL: OnceLock<Vec<ParamInfo>> = OnceLock::new();
    ALL.get_or_init(|| {
        let one = |id, name, min, max, or| {
            // Like any other whole number, but for these.
            let like = crate::params::infos().iter().find(|i| i.id == id::PATTERN).expect("the pattern's parameter");
            ParamInfo { id, name, range: ParamRange::Discrete { min, max }, default_plain: or, ..like.clone() }
        };
        vec![
            one(prop::BARS, "Bars", 1, i64::from(MOST_BARS), 4.0),
            one(prop::THEN, "Then", 0, 3, 0.0),
            one(prop::NOTE, "Note", 0, 128, 0.0),
        ]
    })
    .iter()
    .find(|i| i.id == id)
}

pub fn value(p: &PluginParams, id: u32) -> f64 {
    let n = p.shared.marked();
    let t = p.shared.turn(n);
    match id {
        prop::BARS => f64::from(t.bars),
        prop::THEN => f64::from(t.then as u8),
        _ => f64::from(p.shared.notes[n].load(Relaxed)),
    }
}

pub fn text(p: &PluginParams, id: u32) -> String {
    let v = value(p, id);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    match id {
        prop::BARS if v < 1.5 => "1 bar".into(),
        prop::BARS => format!("{v} bars"),
        prop::THEN => THENS[(v as usize).min(3)].into(),
        _ if p.shared.learn_note.load(Relaxed) == p.shared.marked() + 1 => "Play a note".into(),
        _ if v < 0.5 => "None".into(),
        _ => note_name(v as u8 - 1),
    }
}

pub fn parse(id: u32, t: &str) -> Option<f64> {
    let t = t.trim();
    match id {
        prop::BARS => t.split_whitespace().next()?.parse().ok(),
        prop::THEN => None,
        _ if t.is_empty() || t.eq_ignore_ascii_case("none") => Some(0.0),
        _ => parse_note(t).map(|k| f64::from(k) + 1.0),
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn set(p: &PluginParams, id: u32, v: f64) {
    let n = p.shared.marked();
    let t = p.shared.turn(n);
    match id {
        prop::BARS => p.shared.set_turn(n, Turn { bars: v.round() as u16, ..t }),
        prop::THEN => p.shared.set_turn(n, Turn { then: Then::ALL[(v.round() as usize).min(3)], ..t }),
        _ => p.shared.assign(n, (v.round() as u8).checked_sub(1)),
    }
}

pub fn entries(id: u32) -> Vec<(f64, String)> {
    if id == prop::THEN { (0..4u8).map(|n| (f64::from(n), THENS[usize::from(n)].into())).collect() } else { Vec::new() }
}
