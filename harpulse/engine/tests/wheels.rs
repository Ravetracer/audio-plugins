//! The wheels, by themselves and through the sequencer.

use std::collections::HashSet;

use harpulse_engine::seq::{Clock, Event, Input, Mode, Output, Sequencer, Settings};
use harpulse_engine::wheels::{Dot, Edge, Hit, Hoop, Hoops, Ink, LONGEST, MOST_HOOPS, NONE, PENS, Pen, Rules, Scenery, TEETH, Touch, Wheels, rung};

fn hoop(x: f64, y: f64, r: f64) -> Hoop {
    Hoop { p: [x, y], size: [r; 2], ..Hoop::default() }
}
fn hoops() -> Hoops {
    let leaning = Hoop { size: [0.38, 0.24], tilt: 30.0, plays: Edge::Out, ..hoop(-0.42, -0.2, 0.3) };
    Hoops::new(&[hoop(0.3, 0.34, 0.42), Hoop { plays: Edge::In, ..hoop(0.45, -0.2, 0.26) }, leaning])
}
fn pen(teeth: u8, far: f64, ink: Ink) -> Pen {
    Pen { on: true, teeth, far, ink, ..Pen::default() }
}
fn pens(some: &[Pen]) -> [Pen; PENS] {
    std::array::from_fn(|n| some.get(n).copied().unwrap_or_default())
}
fn lively() -> Rules {
    let p = pens(&[pen(36, 0.85, Ink::Own), Pen { turn: 0.3, ..pen(40, 0.9, Ink::Every) }, pen(52, 0.5, Ink::Silent)]);
    Rules { pens: p, lap: 4.0, quantize: 0.4, ..Rules::default() }
}
fn new(w: &Rules, s: &Hoops, from: f64) -> Wheels {
    let mut b = Wheels::default();
    b.set_hoops(s);
    b.seek(w, from);
    b
}
fn go(b: &mut Wheels, w: &Rules, to: f64, step: f64) -> Vec<Hit> {
    let mut out = Vec::with_capacity(100_000);
    while b.time() < to {
        let t = (b.time() + step).min(to);
        b.run(w, true, t, &mut out);
    }
    out
}
fn play(w: &Rules, from: f64, to: f64, step: f64) -> Vec<Hit> {
    go(&mut new(w, &hoops(), from), w, to, step)
}
fn same(a: &[Hit], b: &[Hit], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    let bare = |h: &Hit| Hit { t: 0.0, since: 0.0, number: 0, ..*h };
    for (x, y) in a.iter().zip(b) {
        assert!((x.t - y.t).abs() < 2e-6 && bare(x) == bare(y), "{what}: {x:?} {y:?}");
    }
}
fn seen(b: &Wheels) -> Scenery {
    let mut s = Scenery::default();
    b.show(&mut s);
    s
}
fn drawn(b: &Wheels) -> [Vec<Dot>; PENS] {
    seen(b).lines.map(|l| if l.count == 0 { Vec::new() } else { l.dots[..=l.count].to_vec() })
}

fn kinds() -> Vec<Rules> {
    let l = lively();
    vec![
        l,
        Rules { quantize: 1.0, ..l },
        Rules { quantize: 0.0, lap: 16.0, ..l },
        Rules { last: Some(1), quantize: 1.0, grid: Some(0.125), ..l },
        Rules { last: Some(3), rising: true, chance: 0.6, lap: 32.0, ..l },
        Rules { lap: 2.0, chance: 0.5, ..l },
    ]
}

#[test]
fn block_sizes_change_nothing() {
    for (i, w) in kinds().iter().enumerate() {
        let a = play(w, 0.0, 70.0, 0.25);
        assert!(a.len() > 40, "{i}: {}", a.len());
        assert!(a.windows(2).all(|h| h[0].t <= h[1].t));
        for step in [0.0107, 0.333, 3.0] {
            same(&a, &play(w, 0.0, 70.0, step), &format!("rules {i}, blocks of {step}"));
        }
    }
}

#[test]
fn every_place_in_the_song_plays_the_same() {
    for (i, w) in kinds().iter().enumerate() {
        let mut b = new(w, &hoops(), 0.0);
        let all = go(&mut b, w, 70.0, 0.1);
        for from in [0.3, 7.97, 20.0, 33.333, 48.0, 63.0] {
            let mut c = new(w, &hoops(), from);
            let late: Vec<_> = go(&mut c, w, 70.0, 0.1);
            let rest: Vec<_> = all.iter().filter(|h| h.t >= from - 1e-6).copied().collect();
            same(&rest, &late, &format!("rules {i} from {from}"));
            // And looks the same, but for ink that has dried up.
            for (x, y) in drawn(&b).iter().zip(&drawn(&c)) {
                let n = if w.last.is_some() { x.len().min(y.len()).saturating_sub(1) } else { x.len().max(y.len()) };
                assert!(x.len() >= n && y.len() >= n && x[x.len() - n..] == y[y.len() - n..], "rules {i} from {from}");
            }
        }
    }
}

#[test]
fn figures_close() {
    for (teeth, petals, laps) in [(36, 8, 3), (40, 12, 5), (32, 3, 1), (24, 4, 1), (35, 96, 35), (84, 8, 7)] {
        assert_eq!(pen(teeth, 0.5, Ink::Silent).figure(), (petals, laps));
    }
    for teeth in TEETH {
        let p = pen(teeth, 0.9, Ink::Silent);
        let (a, b) = (p.place(0.0), p.place(p.steps() as f64 - 1e-6));
        assert!((a.pen[0] - b.pen[0]).hypot(a.pen[1] - b.pen[1]) < 1e-6 && a.pen[1] < 0.0);
        assert!(usize::try_from(p.steps()).unwrap() <= LONGEST);
        // Never out of the ring.
        assert!((0..p.steps()).all(|k| { let q = p.place(k as f64).pen; q[0].hypot(q[1]) < 1.0 }));
    }
}

/// The rhythm comes round when the figure is closed.
#[test]
fn a_closed_figure_plays_again() {
    let w = Rules { pens: pens(&[pen(36, 0.85, Ink::Own)]), quantize: 0.0, ..Rules::default() };
    let a = play(&w, 0.0, 36.0, 0.1);
    let turn = |n: f64| a.iter().filter(|h| h.since >= n * 12.0 && h.since < (n + 1.0) * 12.0).map(|h| (h.since - n * 12.0, h.p)).collect::<Vec<_>>();
    let (one, two) = (turn(1.0), turn(2.0));
    assert!(one.len() > 20 && one.len() == two.len());
    assert!(one.iter().zip(&two).all(|(a, b)| (a.0 - b.0).abs() < 1e-6 && a.1 == b.1));
    // Eight petals in three laps cross themselves sixteen times.
    let ink = a.iter().filter(|h| h.hoop == NONE && h.since < 12.0).count();
    assert_eq!(ink, 16);
}

/// What a pen plays is where its line crosses a hoop or a line, and nowhere else.
#[test]
fn what_is_seen_is_what_is_heard() {
    let w = Rules { quantize: 0.0, ..lively() };
    let all = hoops();
    let mut b = new(&w, &all, 0.0);
    let hits = go(&mut b, &w, 11.0, 0.05);
    let mut want = 0;
    for (n, line) in drawn(&b).iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let at = |d: &Dot| [f64::from(d.p[0]), f64::from(d.p[1])];
        // One step more is drawn than is played.
        let steps = (11.0 / w.step(n)).floor() as usize;
        for h in all.all() {
            let sides: Vec<bool> = line[..=steps].iter().map(|d| h.holds(at(d))).collect();
            want += sides.windows(2).filter(|s| if s[1] { !s[0] && h.plays != Edge::Out } else { s[0] && h.plays != Edge::In }).count();
        }
    }
    let on_hoops: Vec<_> = hits.iter().filter(|h| h.hoop != NONE).collect();
    assert!(want > 30 && on_hoops.len().abs_diff(want) <= 2, "{} {want}", on_hoops.len());
    for h in on_hoops {
        let q = all.all()[usize::from(h.hoop)].inner(h.p);
        assert!((q[0].hypot(q[1]) - 1.0).abs() < 1e-9);
        // The pen is there at that moment, but for how a step is a straight line.
        let p = w.pens[usize::from(h.pen)];
        let pen = p.place(h.since / w.step(usize::from(h.pen))).pen;
        assert!((pen[0] - h.p[0]).hypot(pen[1] - h.p[1]) < 0.01, "{h:?} {pen:?}");
    }
    // Pen 1 plays its own line, pen 2 that of anyone, pen 3 none.
    let ink = |n| hits.iter().filter(|h| h.hoop == NONE && h.pen == n).count();
    assert!(ink(0) > 5 && ink(1) > 20 && ink(2) == 0);
}

#[test]
fn ink_dries_up() {
    let count = |last| {
        let w = Rules { pens: pens(&[pen(35, 0.8, Ink::Own)]), last, quantize: 0.0, ..Rules::default() };
        play(&w, 0.0, 80.0, 0.25).iter().filter(|h| h.hoop == NONE).count()
    };
    let (one, four, all) = (count(Some(1)), count(Some(4)), count(None));
    assert!(0 < one && one < four && four < all, "{one} {four} {all}");
}

/// A figure crosses itself at few distances from its middle, but at many heights.
#[test]
fn ink_by_distance_or_by_height() {
    let notes = |rising| {
        let w = Rules { pens: pens(&[pen(40, 0.9, Ink::Own)]), rising, quantize: 0.0, lap: 8.0, ..Rules::default() };
        let hits = go(&mut new(&w, &Hoops::default(), 0.0), &w, 40.0, 0.25);
        assert!(hits.len() > 40);
        // Further out, or further up, is higher.
        let up = |h: &Hit| if rising { -h.p[1] } else { h.p[0].hypot(h.p[1]) };
        assert!(hits.iter().all(|a| hits.iter().all(|b| up(a) < up(b) + 1e-6 || a.rung(20) >= b.rung(20))));
        hits.iter().map(|h| h.rung(20)).collect::<HashSet<_>>().len()
    };
    let (out, up) = (notes(false), notes(true));
    assert!(out >= 3 && up > 2 * out, "{out} {up}");
}

#[test]
fn notes_go_up_the_side() {
    // Big is deep, and the lowest place of a hoop its lowest note.
    let h = |r| hoop(0.0, 0.0, r);
    assert!(h(0.8).depth() > h(0.3).depth() && h(0.05).depth() == 0.0 && h(1.0).depth() == 1.0);
    let leaning = Hoop { size: [0.5, 0.1], tilt: 90.0, ..h(0.5) };
    assert!((leaning.half() - 0.5).abs() < 1e-9 && leaning.up(0.5) == 0.0 && leaning.up(-0.5) == 1.0);
    assert_eq!((rung(1.0, 0.0, 4, 20), rung(1.0, 1.0, 4, 20), rung(0.0, 0.0, 4, 20), rung(0.0, 1.0, 4, 20)), (0, 4, 15, 19));
    // However few there are.
    for count in 0..4 {
        for (depth, up) in [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
            assert!(rung(depth, up, 14, count) < count.max(1));
        }
    }
}

#[test]
fn rules_that_change_meanwhile() {
    let w = lively();
    let mut b = new(&w, &hoops(), 0.0);
    go(&mut b, &w, 10.0, 0.1);
    // A pen that is moved a little draws on; one that is moved far is lifted.
    let near = Rules { pens: std::array::from_fn(|n| Pen { far: w.pens[n].far - 0.02, ..w.pens[n] }), ..w };
    let before = seen(&b);
    go(&mut b, &near, 10.5, 0.1);
    let after = seen(&b);
    assert_eq!(before.lines[0].number, after.lines[0].number);
    assert!(after.lines[0].dots[1..=after.lines[0].count].iter().all(|d| !d.lifted));
    let far = Rules { pens: std::array::from_fn(|n| Pen { turn: w.pens[n].turn + 0.5, ..w.pens[n] }), ..w };
    go(&mut b, &far, 11.0, 0.1);
    let l = &seen(&b).lines[0];
    assert_eq!(l.dots[1..=l.count].iter().filter(|d| d.lifted).count(), 1);
    // Another wheel has drawn what it would have.
    let other = Rules { pens: pens(&[pen(42, 0.7, Ink::Own)]), ..w };
    go(&mut b, &other, 20.0, 0.1);
    let mut c = new(&other, &hoops(), 0.0);
    go(&mut c, &other, 20.0, 0.1);
    assert_eq!(drawn(&b)[0], drawn(&c)[0]);
    assert!(drawn(&b)[1].is_empty());
}

#[test]
fn a_hoop_pulled_over_a_pen_plays() {
    let w = Rules { quantize: 0.0, ..Rules::default() };
    let away = Hoops::new(&[hoop(0.0, 0.9, 0.05)]);
    let mut b = new(&w, &away, 0.0);
    go(&mut b, &w, 0.1, 0.1);
    let at = w.pens[0].place(0.1 / w.step(0)).pen;
    b.set_hoops(&Hoops::new(&[hoop(at[0], at[1], 0.2)]));
    let hits = go(&mut b, &w, 0.12, 0.02);
    assert!(hits.len() == 1 && hits[0].hoop == 0, "{hits:?}");
}

#[test]
fn the_picture_is_told_only_what_is_new() {
    let w = Rules { last: Some(2), ..lively() };
    let mut b = new(&w, &hoops(), 0.0);
    let mut s = Scenery::default();
    for n in 1..400 {
        go(&mut b, &w, f64::from(n) * 0.13, 0.13);
        b.show(&mut s);
        let all = seen(&b);
        for (a, b) in s.lines.iter().zip(&all.lines) {
            assert!(a.count == b.count && a.number == b.number && (a.count == 0 || a.dots[..=a.count] == b.dots[..=b.count]));
        }
    }
}

#[test]
fn odd_hoops_are_put_right() {
    let mut s = Hoops::default();
    for n in 0..MOST_HOOPS + 3 {
        let h = Hoop { p: [f64::NAN, 9.0], size: [f64::INFINITY, -1.0], tilt: 370.0, span: 99, channel: 44, ..Hoop::default() };
        assert_eq!(s.add(h), (n < MOST_HOOPS).then_some(n));
    }
    let h = s.all()[3];
    assert_eq!((h.p, h.size, h.tilt, h.span, h.channel), ([0.0, 1.0], [0.2, 0.05], 10.0, 14, 16));
    s.remove(3);
    s.remove(77);
    assert_eq!(s.all().len(), MOST_HOOPS - 1);
}

/// The fastest of some tries: others share the machine.
fn quickest(mut f: impl FnMut()) -> f64 {
    (0..12)
        .map(|_| {
            let t = std::time::Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1e3
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn the_most_there_can_be() {
    let p = pens(&[pen(35, 0.95, Ink::Every), pen(45, 1.0, Ink::Every), pen(63, 0.8, Ink::Every), pen(75, 1.0, Ink::Every)]);
    let w = Rules { pens: p, lap: 2.0, quantize: 0.0, ..Rules::default() };
    let all = Hoops::new(&std::array::from_fn::<_, MOST_HOOPS, _>(|n| hoop(0.0, 0.0, 0.1 * (n + 1) as f64)));
    let mut b = new(&w, &all, 0.0);
    let jump = quickest(|| b.seek(&w, 1007.9));
    let mut out = Vec::with_capacity(1 << 17);
    let mut n = 0;
    let run = quickest(|| {
        for _ in 0..1000 {
            n += 1;
            b.run(&w, true, 1007.9 + f64::from(n) * 0.0053, &mut out);
        }
    });
    println!("jump: {jump:.2} ms, {run:.1} us a block, {:.0} notes a beat", out.len() as f64 / (f64::from(n) * 0.0053));
    assert!(cfg!(debug_assertions) || jump < 5.0, "{jump} ms");
}

// ---- through the sequencer ------------------------------------------------

struct Host {
    seq: Sequencer,
    s: Settings,
    playing: bool,
    beat: f64,
    frame: usize,
    got: Vec<Event>,
}

const RATE: f64 = 48_000.0;

impl Host {
    fn new(s: Settings) -> Self {
        let s = Settings { mode: Mode::Wheels, ..s };
        let mut seq = Sequencer::default();
        seq.set_hoops(&hoops());
        Self { seq, s, playing: true, beat: 0.0, frame: 0, got: Vec::new() }
    }
    fn run(&mut self, frames: usize, block: usize, input: &[Input]) -> &mut Self {
        let mut out = Output::default();
        let mut done = 0;
        while done < frames {
            let n = block.min(frames - done);
            out.clear();
            let clock = Clock { sample_rate: RATE, tempo: Some(120.0), playing: self.playing, position: Some(self.beat) };
            let evs = input.iter().filter(|e| (done..done + n).contains(&e.frame));
            let evs: Vec<_> = evs.map(|e| Input { frame: e.frame - done, ..*e }).collect();
            self.seq.process(&self.s, &clock, n, &evs, &mut out);
            out.events.sort_by_key(|e| e.frame);
            self.got.extend(out.events.iter().map(|e| Event { frame: e.frame + self.frame, ..*e }));
            self.frame += n;
            done += n;
            if self.playing {
                self.beat += n as f64 / RATE * 2.0;
            }
        }
        self
    }
    fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.got)
    }
}

fn ons(e: &[Event]) -> Vec<Event> {
    e.iter().filter(|e| e.velocity > 0).copied().collect()
}

fn hanging(ev: &[Event]) -> HashSet<(u8, u8)> {
    let mut open = HashSet::new();
    for e in ev {
        if e.velocity > 0 {
            assert!(open.insert((e.channel, e.key)), "double on {e:?}");
        } else {
            assert!(open.remove(&(e.channel, e.key)), "stray off {e:?}");
        }
    }
    open
}

#[test]
fn notes_are_in_key_and_end() {
    let s = Settings { scale: 0b1010_1011_0101, pen_channels: [2, 5, 5, 5], pen_octaves: [0, 1, 0, 0], wheels: lively(), ..Settings::default() };
    let mut h = Host::new(s);
    h.run(48_000 * 20, 333, &[]);
    assert!(!h.seq.wheels().still());
    h.playing = false;
    h.run(48_000 * 4, 512, &[]);
    let e = h.take();
    assert!(hanging(&e).is_empty());
    let on = ons(&e);
    assert!(on.len() > 60 && on.iter().all(|e| 0b1010_1011_0101 & 1 << (e.key % 12) != 0));
    assert!(on.iter().any(|e| e.channel == 2) && on.iter().any(|e| e.channel == 5));
    assert!(on.iter().all(|e| [2, 5].contains(&e.channel) && (s.vel_min..=s.vel_max).contains(&e.velocity)));
    assert!(on.iter().map(|e| e.key).collect::<HashSet<_>>().len() > 5);
    assert!(h.seq.wheels().still());
    // They stand where they stood.
    let there = drawn(h.seq.wheels());
    let at = h.seq.wheels().time();
    assert!((at - 40.0).abs() < 1e-6);
    h.run(48_000 * 4, 512, &[]);
    assert!(h.take().is_empty() && drawn(h.seq.wheels()) == there && h.seq.wheels().time() == at);
}

/// What still sounds after a stop does not depend on the blocks either.
#[test]
fn after_a_stop_blocks_change_nothing() {
    let mut late = 0;
    for n in 0..24 {
        let stop = 48_000 + n * 1111;
        let play = |block| {
            let mut h = Host::new(Settings { wheels: Rules { quantize: 1.0, grid: Some(0.5), ..lively() }, ..Settings::default() });
            h.run(stop, block, &[]);
            h.playing = false;
            h.run(48_000 * 3, block, &[]);
            let mut e: Vec<_> = h.take().iter().map(|e| (e.channel, e.key, e.frame, e.velocity)).collect();
            e.sort_unstable();
            e
        };
        let a = play(4000);
        late += a.iter().filter(|e| e.3 > 0 && e.2 > stop).count();
        for block in [32, 1000] {
            let b = play(block);
            assert_eq!(a.len(), b.len());
            for (x, y) in a.iter().zip(&b) {
                assert!((x.0, x.1, x.3) == (y.0, y.1, y.3) && x.2.abs_diff(y.2) <= 1, "stop {stop}, blocks of {block}: {x:?} {y:?}");
            }
        }
    }
    assert!(late > 5, "{late}");
}

#[test]
fn by_hand_while_nothing_runs() {
    let mut h = Host::new(Settings { wheels: lively(), ..Settings::default() });
    h.run(48_000, 512, &[]);
    h.playing = false;
    h.run(48_000, 512, &[]);
    h.take();
    let (at, there) = (h.seq.wheels().time(), drawn(h.seq.wheels()));
    let s = h.s;
    // Low down in a hoop, and high up.
    for y in [0.74, -0.06] {
        h.seq.touch_wheels(&s, Touch::Pluck { hoop: 0, p: [0.3, y] });
        h.run(48_000 * 3, 512, &[]);
    }
    let e = h.take();
    let on = ons(&e);
    assert!(on.len() == 2 && on[0].frame == 96_000 && on[0].key < on[1].key && hanging(&e).is_empty(), "{on:?}");
    assert!(h.seq.wheels().still() && h.seq.wheels().time() == at && drawn(h.seq.wheels()) == there);
    // Not even without tails, and never what is not there.
    h.s.tails = false;
    let s = h.s;
    h.seq.touch_wheels(&s, Touch::Pluck { hoop: 0, p: [0.3, 0.7] });
    h.seq.touch_wheels(&s, Touch::Pluck { hoop: 7, p: [0.3, 0.7] });
    h.run(48_000 * 3, 512, &[]);
    assert_eq!(ons(&h.take()).len(), 1);
}

#[test]
fn a_hoop_has_a_channel_of_its_own() {
    let play = |channel| {
        let mut h = Host::new(Settings::default());
        h.seq.set_hoops(&Hoops::new(&[Hoop { channel, ..hoop(0.3, 0.34, 0.42) }]));
        h.run(48_000 * 10, 512, &[]);
        ons(&h.take())
    };
    let (a, b) = (play(0), play(9));
    assert!(a.len() > 5 && a.len() == b.len());
    assert!(a.iter().zip(&b).all(|(a, b)| (a.frame, a.key) == (b.frame, b.key) && (a.channel, b.channel) == (0, 8)));
}

#[test]
fn a_key_lets_them_turn() {
    let mut h = Host::new(Settings { keyboard: true, retrigger: true, wheels: lively(), ..Settings::default() });
    h.playing = false;
    h.run(48_000, 256, &[]);
    assert!(h.take().is_empty());
    let key = |frame, velocity| Input { frame, key: 65, velocity };
    h.run(48_000 * 4, 256, &[key(100, 90)]);
    let a = h.take();
    h.run(48_000 * 10, 256, &[key(100, 0)]);
    let late = h.take();
    assert!(hanging(&[a.clone(), late].concat()).is_empty());
    assert!(a.iter().all(|e| e.key >= 65) && ons(&a).len() > 5);
    // The same again with the next key.
    let from = h.frame;
    h.run(48_000 * 4, 256, &[key(100, 90)]);
    let first = |e: &[Event], from: usize| ons(e).iter().map(|e| (e.frame - from, e.key)).collect::<Vec<_>>();
    assert_eq!(first(&a, 48_000), first(&h.take(), from));
}
