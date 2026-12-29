//! Which pattern plays, and when another takes over.
//!
//! What a pattern holds is no business of this module: here it is a number, how many bars
//! it plays and what comes then. Times are beats (quarter notes), in the song while the
//! host plays, or from the start of whatever else runs. The way through the patterns is
//! worked out from the song's beginning, so the same bar always plays the same pattern.

pub const PATTERNS: usize = 16;
/// The most bars a pattern can play.
pub const MOST_BARS: u16 = 128;

/// What comes after a pattern has played its bars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Then {
    /// The next one there is, and after the last the first.
    #[default]
    Next,
    First,
    /// Another one.
    Random,
    /// Itself.
    Stay,
}

impl Then {
    pub const ALL: [Self; 4] = [Self::Next, Self::First, Self::Random, Self::Stay];
}

/// When a pattern that was picked by hand, note or automation takes over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    AtOnce,
    Beat,
    #[default]
    Bar,
    /// When the one that plays has played its bars.
    End,
}

impl When {
    pub const ALL: [Self; 4] = [Self::AtOnce, Self::Beat, Self::Bar, Self::End];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    /// Whether there is anything in this pattern.
    pub used: bool,
    pub bars: u16,
    pub then: Then,
}

impl Default for Turn {
    fn default() -> Self {
        Self { used: false, bars: 4, then: Then::Next }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub turns: [Turn; PATTERNS],
    /// One after another, by themselves.
    pub advance: bool,
    pub when: When,
    /// A new pattern begins from its start, rather than where the song is.
    pub start_over: bool,
    /// Beats in a bar.
    pub bar: f64,
}

impl Default for Plan {
    fn default() -> Self {
        Self { turns: Default::default(), advance: false, when: When::Bar, start_over: false, bar: 4.0 }
    }
}

impl Plan {
    fn first(&self) -> Option<usize> {
        self.turns.iter().position(|t| t.used)
    }

    /// How long a pattern plays, in beats.
    fn beats(&self, n: usize) -> f64 {
        f64::from(self.turns[n].bars.clamp(1, MOST_BARS)) * self.bar.max(0.25)
    }

    fn after(&self, n: usize, turn: u64) -> usize {
        let used = |n: &usize| self.turns[*n].used;
        match self.turns[n].then {
            Then::Stay => n,
            Then::Next => (1..=PATTERNS).map(|i| (n + i) % PATTERNS).find(used).unwrap_or(n),
            Then::First => self.first().unwrap_or(n),
            Then::Random => {
                let others = || (0..PATTERNS).filter(used).filter(|i| *i != n);
                let count = others().count() as u64;
                if count == 0 {
                    return n;
                }
                #[allow(clippy::cast_possible_truncation)]
                let pick = (mix(turn << 8 | n as u64) % count) as usize;
                others().nth(pick).unwrap_or(n)
            }
        }
    }
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ x >> 31
}

/// What the patterns go by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Time {
    /// Nothing moves.
    Still,
    /// The place in the song.
    Song(f64),
    /// Runs without the host, from 0.
    Free,
}

/// Another pattern, and where in time it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub to: usize,
    /// Its bars count from here.
    began: f64,
    /// And what it plays from here.
    origin: f64,
    turn: u64,
}

/// So late a pick still counts for the beat it missed.
const LATE: f64 = 0.03;
const EPS: f64 = 1e-6;
/// More than any song has.
const TURNS: usize = 100_000;

#[derive(Clone, Copy, Debug)]
pub struct Conductor {
    current: usize,
    began: f64,
    origin: f64,
    turn: u64,
    time: f64,
    going: Time,
    wanted: Option<usize>,
    /// A jump in the song led here; it cannot wait.
    due: Option<Change>,
}

impl Default for Conductor {
    fn default() -> Self {
        Self { current: 0, began: 0.0, origin: 0.0, turn: 0, time: 0.0, going: Time::Still, wanted: None, due: None }
    }
}

impl Conductor {
    #[must_use]
    pub fn current(&self) -> usize {
        self.current
    }
    #[must_use]
    pub fn wanted(&self) -> Option<usize> {
        self.wanted
    }
    #[must_use]
    pub fn moving(&self) -> bool {
        self.going != Time::Still
    }
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time
    }
    /// Where what plays has its beginning.
    #[must_use]
    pub fn origin(&self) -> f64 {
        self.origin
    }
    /// How much of its bars the pattern has played, 0..1.
    #[must_use]
    pub fn progress(&self, plan: &Plan) -> f64 {
        if self.moving() { ((self.time - self.began) / plan.beats(self.current)).rem_euclid(1.0) } else { 0.0 }
    }

    /// Someone else changed the pattern.
    pub fn set_current(&mut self, n: usize) {
        if n != self.current {
            self.current = n;
            self.wanted = None;
            self.due = None;
        }
    }

    /// The pattern to change to when it is time; the one that plays takes the wish back.
    pub fn pick(&mut self, n: usize) {
        self.wanted = Some(n).filter(|n| *n != self.current && *n < PATTERNS);
    }

    /// At the start of a block. A start or a jump finds the pattern that belongs there.
    pub fn follow(&mut self, plan: &Plan, t: Time) {
        let on = match (t, self.going) {
            (Time::Still, _) | (Time::Free, Time::Free) => true,
            (Time::Song(p), Time::Song(_)) => (p - self.time).abs() <= 1e-3,
            _ => false,
        };
        self.going = t;
        match t {
            Time::Still => (self.time, self.began, self.origin, self.turn) = (0.0, 0.0, 0.0, 0),
            Time::Song(p) => self.time = p,
            Time::Free if !on => self.time = 0.0,
            Time::Free => {}
        }
        if on {
            return;
        }
        (self.began, self.origin, self.turn, self.due) = (0.0, 0.0, 0, None);
        let Some(first) = plan.first().filter(|_| plan.advance) else { return };
        let mut at = Change { to: first, began: 0.0, origin: 0.0, turn: 0 };
        for _ in 0..TURNS {
            let end = at.began + plan.beats(at.to);
            if plan.turns[at.to].then == Then::Stay || self.time < end - EPS {
                break;
            }
            at = Self::turned(plan, at, end);
        }
        if at.to == self.current { self.arrive(at) } else { self.due = Some(at) }
    }

    fn turned(plan: &Plan, at: Change, end: f64) -> Change {
        let to = plan.after(at.to, at.turn);
        // One that follows itself just goes on.
        let origin = if plan.start_over && to != at.to { end } else { at.origin };
        Change { to, began: end, origin, turn: at.turn + 1 }
    }

    /// The next of the places `grid` beats apart, from `from` on: how far it is, and where.
    /// One just missed is now.
    fn place(&self, from: f64, grid: f64) -> (f64, f64) {
        let last = from + ((self.time - from) / grid + EPS).floor() * grid;
        let next = last + grid;
        if self.time - last <= LATE { (0.0, last) } else { ((next - self.time).max(0.0), next) }
    }

    /// The next change, and how many beats from now.
    pub fn next(&mut self, plan: &Plan) -> Option<(f64, Change)> {
        if let Some(d) = self.due {
            return Some((0.0, d));
        }
        self.wanted = self.wanted.filter(|n| plan.turns[*n].used);
        let len = plan.beats(self.current);
        let end = self.place(self.began, len);
        let wish = self.wanted.map(|to| {
            let ((after, began), at_once) = match plan.when {
                _ if !self.moving() => ((0.0, 0.0), false),
                // Its bars count from a bar line all the same.
                When::AtOnce => ((0.0, (self.time / plan.bar + EPS).floor() * plan.bar), true),
                When::Beat => (self.place(0.0, 1.0), false),
                When::Bar => (self.place(0.0, plan.bar.max(0.25)), false),
                // Just begun is not at its end.
                When::End if end.1 <= self.began + EPS => ((self.began + len - self.time, self.began + len), false),
                When::End => (end, false),
            };
            let start = if at_once { self.time } else { began };
            (after, Change { to, began, origin: if plan.start_over { start } else { self.origin }, turn: self.turn + 1 })
        });
        let chain = loop {
            if !plan.advance || !self.moving() || plan.turns[self.current].then == Then::Stay {
                break None;
            }
            let (mut after, mut at) = self.place(self.began, len);
            if at <= self.began + EPS {
                (after, at) = (self.began + len - self.time, self.began + len);
            }
            let now = Change { to: self.current, began: self.began, origin: self.origin, turn: self.turn };
            let to = Self::turned(plan, now, at);
            if to.to != self.current {
                break Some((after, to));
            }
            if after > 0.0 {
                break None;
            }
            self.arrive(to);
        };
        match (wish, chain) {
            (Some(w), Some(c)) => Some(if w.0 <= c.0 + EPS { w } else { c }),
            (w, c) => w.or(c),
        }
    }

    /// How far a moment `beats` from now is from here, or if a pick then comes less than `slack`
    /// after its time, that time.
    #[must_use]
    pub fn line(&self, plan: &Plan, beats: f64, slack: f64) -> f64 {
        let (from, grid) = match plan.when {
            _ if !self.moving() => return beats,
            When::AtOnce => return beats,
            When::Beat => (0.0, 1.0),
            When::Bar => (0.0, plan.bar.max(0.25)),
            When::End => (self.began, plan.beats(self.current)),
        };
        let last = from + ((self.time + beats - from) / grid + EPS).floor() * grid - self.time;
        if last >= 0.0 && beats - last <= slack { last } else { beats }
    }

    /// How long ago the pattern's bars began.
    #[must_use]
    pub fn late(&self) -> f64 {
        self.time - self.began
    }

    /// It could not be made, and is to be made before anything else.
    pub fn insist(&mut self, c: Change) {
        self.due = Some(c);
    }

    /// The change has been made.
    pub fn arrive(&mut self, c: Change) {
        self.wanted = self.wanted.filter(|w| *w != c.to);
        (self.current, self.began, self.origin, self.turn, self.due) = (c.to, c.began, c.origin, c.turn, None);
    }

    pub fn go_on(&mut self, beats: f64) {
        if self.moving() {
            self.time += beats;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(used: &[(usize, u16, Then)]) -> Plan {
        let mut p = Plan { advance: true, ..Plan::default() };
        for (n, bars, then) in used {
            p.turns[*n] = Turn { used: true, bars: *bars, then: *then };
        }
        p
    }

    /// What plays at every beat, going there in steps of `by` beats.
    fn heard(p: &Plan, c: &mut Conductor, from: f64, beats: usize, by: f64) -> Vec<usize> {
        let mut out = Vec::new();
        let mut t = from;
        while t < from + beats as f64 - 1e-9 {
            c.follow(p, Time::Song(t));
            let mut left = by;
            while let Some((after, to)) = c.next(p).filter(|n| n.0 < left - 1e-9) {
                c.go_on(after);
                left -= after;
                c.arrive(to);
            }
            if (t - t.round()).abs() < 1e-9 {
                out.push(c.current());
            }
            c.go_on(left);
            t += by;
        }
        out
    }

    #[test]
    fn one_after_another() {
        let p = plan(&[(1, 1, Then::Next), (4, 2, Then::Next), (9, 1, Then::First)]);
        let all = heard(&p, &mut Conductor::default(), 0.0, 32, 0.125);
        let one = [[1; 4], [4; 4], [4; 4], [9; 4]].concat();
        assert_eq!(all, [one.clone(), one].concat());
        // Every place in the song has its pattern, however one got there.
        for from in 0..31 {
            assert_eq!(heard(&p, &mut Conductor::default(), f64::from(from), 1, 0.5), all[from as usize..=from as usize]);
        }
        assert_eq!(heard(&p, &mut Conductor::default(), 0.0, 32, 0.5), all);
        // Before the song it is the first.
        assert_eq!(heard(&p, &mut Conductor::default(), -8.0, 8, 0.5), [1; 8]);
    }

    #[test]
    fn stay_ends_the_way_and_random_is_the_same_every_time() {
        let p = plan(&[(0, 1, Then::Next), (1, 1, Then::Stay), (2, 1, Then::Next)]);
        assert_eq!(heard(&p, &mut Conductor::default(), 0.0, 40, 0.5)[4..], [1; 36]);
        let p = plan(&[(0, 1, Then::Random), (1, 1, Then::Random), (2, 1, Then::Random)]);
        let a = heard(&p, &mut Conductor::default(), 0.0, 160, 0.5);
        assert!((0..3).all(|n| a.contains(&n)));
        assert!(a.chunks(4).zip(a.chunks(4).skip(1)).all(|(x, y)| x[0] != y[0]));
        assert_eq!(heard(&p, &mut Conductor::default(), 100.0, 60, 0.25), a[100..]);
    }

    #[test]
    fn a_pick_waits_for_its_moment() {
        for (when, at) in [(When::AtOnce, 5.5), (When::Beat, 6.0), (When::Bar, 8.0), (When::End, 16.0)] {
            let mut p = plan(&[(0, 4, Then::Next), (3, 4, Then::Next)]);
            (p.advance, p.when) = (false, when);
            let mut c = Conductor::default();
            c.follow(&p, Time::Song(5.5));
            assert!(c.next(&p).is_none());
            c.pick(3);
            let (after, to) = c.next(&p).unwrap();
            assert!((5.5 + after - at).abs() < 1e-9 && to.to == 3, "{when:?}: {after}");
            c.pick(0);
            assert!(c.next(&p).is_none());
            // One that is empty is no choice.
            c.pick(7);
            assert!(c.next(&p).is_none() && c.wanted().is_none());
            // Just missed is not missed.
            let mut c = Conductor::default();
            c.follow(&p, Time::Song(16.01));
            c.pick(3);
            assert_eq!(c.next(&p).unwrap().0, 0.0, "{when:?}");
        }
    }

    #[test]
    fn picked_while_nothing_moves_is_at_once() {
        let mut p = plan(&[(0, 4, Then::Next), (3, 4, Then::Next)]);
        p.when = When::End;
        let mut c = Conductor::default();
        c.follow(&p, Time::Still);
        c.pick(3);
        let (after, to) = c.next(&p).unwrap();
        assert_eq!((after, to.to), (0.0, 3));
        c.arrive(to);
        assert!(c.next(&p).is_none());
        // The song begins with the first.
        c.follow(&p, Time::Song(0.0));
        assert_eq!(c.next(&p).unwrap().1.to, 0);
    }

    #[test]
    fn starting_over_or_going_on() {
        for over in [false, true] {
            let mut p = plan(&[(0, 1, Then::Next), (1, 2, Then::Next)]);
            p.start_over = over;
            let mut c = Conductor::default();
            heard(&p, &mut c, 0.0, 18, 0.5);
            assert_eq!((c.current(), c.origin()), (1, if over { 16.0 } else { 0.0 }));
            // Jumping there comes to the same.
            let mut d = Conductor::default();
            heard(&p, &mut d, 17.0, 1, 0.5);
            assert_eq!((d.current(), d.origin()), (c.current(), c.origin()));
            // One alone never starts over.
            let mut c = Conductor::default();
            heard(&Plan { turns: plan(&[(0, 1, Then::Next)]).turns, ..p }, &mut c, 0.0, 18, 0.5);
            assert_eq!(c.origin(), 0.0);
        }
    }

    #[test]
    fn a_pick_leads_on_from_there() {
        let mut p = plan(&[(0, 1, Then::Next), (1, 1, Then::Next), (2, 1, Then::Next), (3, 1, Then::Next)]);
        p.when = When::Bar;
        let mut c = Conductor::default();
        heard(&p, &mut c, 0.0, 2, 0.5);
        c.pick(2);
        assert_eq!(heard(&p, &mut c, 2.0, 14, 0.5), [&[0; 2][..], &[2; 4], &[3; 4], &[0; 4]].concat());
    }
}
