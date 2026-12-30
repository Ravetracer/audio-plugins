//! The shapes, by themselves and through the sequencer.

use std::collections::HashSet;

use harpulse_engine::seq::{Clock, Event, Input, Mode, Output, Sequencer, Settings};
use harpulse_engine::shapes::{
    Answer, EACH, Edge, Hit, Hits, KINDS, Kind, MOST, Rules, Scenery, Shapes, Sketch, Touch, WIDE, Zone, corners, rung,
};

/// A band from top to bottom, a box that plays both ways, and lines.
fn sketch() -> Sketch {
    let zone = |x, y, w, h, plays| Zone { p: [x, y], size: [w, h], plays, ..Zone::default() };
    Sketch::new(&[zone(0.35, 0.0, 0.3, 1.0, Edge::In), zone(0.8, 0.3, 0.25, 0.4, Edge::Both)], &[[8, 16], [16, 24], [8, 24], [0, 9]])
}
fn lively() -> Rules {
    Rules { seed: 3, count: [1, 2, 2, 1, 1, 1], quantize: 0.4, answer: Answer::On, hits: Hits::All, spin: 0.6, ..Rules::default() }
}
fn new(w: &Rules, s: &Sketch, from: f64) -> Shapes {
    let mut b = Shapes::default();
    b.set_sketch(s);
    b.seek(w, from, 1);
    b
}
fn go(b: &mut Shapes, w: &Rules, to: f64, step: f64) -> Vec<Hit> {
    let mut out = Vec::with_capacity(100_000);
    while b.time() < to {
        let t = (b.time() + step).min(to);
        b.run(w, true, t, &mut out);
    }
    out
}
fn play(w: &Rules, from: f64, to: f64, step: f64) -> Vec<Hit> {
    go(&mut new(w, &sketch(), from), w, to, step)
}
fn same(a: &[Hit], b: &[Hit], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    for (x, y) in a.iter().zip(b) {
        assert!((x.t - y.t).abs() < 2e-6 && Hit { t: 0.0, ..*x } == Hit { t: 0.0, ..*y }, "{what}: {x:?} {y:?}");
    }
}
fn seen(b: &Shapes) -> Scenery {
    let mut s = Scenery::default();
    b.show(&mut s);
    s
}
fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

const KINDS_OF: [(f64, Option<u16>); 6] = [(1.0, None), (0.3, None), (2.0, None), (1.0, Some(4)), (1.0, Some(16)), (0.3, Some(8))];

#[test]
fn block_sizes_change_nothing() {
    for (speed, repeat) in KINDS_OF {
        let w = Rules { speed, repeat, ..lively() };
        let a = play(&w, 0.0, 70.0, 0.25);
        assert!(a.len() > 40, "{}", a.len());
        assert!(a.windows(2).all(|h| h[0].t <= h[1].t));
        for step in [0.0107, 0.333, 3.0] {
            same(&a, &play(&w, 0.0, 70.0, step), &format!("speed {speed}, {repeat:?}, blocks of {step}"));
        }
    }
}

#[test]
fn every_place_in_the_song_plays_the_same() {
    for (speed, repeat) in KINDS_OF {
        let w = Rules { speed, repeat, ..lively() };
        let all = play(&w, 0.0, 150.0, 0.1);
        for from in [0.0, 5.0, 17.3, 32.0, 63.99, 66.0, 128.0, 130.01] {
            let later: Vec<_> = all.iter().filter(|h| h.t >= from - 1e-6).copied().collect();
            same(&later, &play(&w, from, 150.0, 0.1), &format!("speed {speed}, {repeat:?} from {from}"));
        }
    }
}

#[test]
fn it_repeats() {
    let w = Rules { repeat: Some(8), ..lively() };
    let all = play(&w, 0.0, 32.0, 0.1);
    let part = |n: f64| all.iter().filter(|h| (n * 8.0 - 1e-6..n * 8.0 + 8.0 - 1e-6).contains(&h.t)).collect::<Vec<_>>();
    let (a, b) = (part(1.0), part(2.0));
    assert!(a.len() > 5 && a.len() == b.len());
    assert!(a.iter().zip(&b).all(|(x, y)| (x.t + 8.0 - y.t).abs() < 1e-9 && (x.shape, x.corner) == (y.shape, y.corner)));
}

#[test]
fn seeds_and_starts_differ() {
    let what = |w: &Rules, salt| {
        let mut b = Shapes::default();
        b.set_sketch(&sketch());
        b.seek(w, 0.0, salt);
        go(&mut b, w, 16.0, 0.1).iter().map(|h| (h.t.to_bits(), h.shape, h.corner)).collect::<Vec<_>>()
    };
    let w = lively();
    assert_eq!(what(&w, 1), what(&w, 2));
    assert_ne!(what(&w, 1), what(&Rules { seed: 1, ..w }, 1));
    let fresh = Rules { fresh: true, ..w };
    assert_ne!(what(&fresh, 1), what(&fresh, 2));
    let mut b = new(&w, &sketch(), 0.0);
    go(&mut b, &w, 10.0, 0.1);
    let other = Rules { seed: 9, ..w };
    same(&go(&mut b, &other, 40.0, 0.1), &play(&other, 10.0, 40.0, 0.1), "another seed");
}

/// Settings mean what they say.
#[test]
fn how_many_and_how_loud() {
    let band = Sketch::new(&[Zone { p: [0.42, 0.0], size: [0.36, 1.0], ..Zone::default() }], &[]);
    let run = |w: Rules, s: &Sketch| {
        let all: Vec<_> = (0..6)
            .flat_map(|seed| {
                let w = Rules { seed, ..w };
                go(&mut new(&w, s, 0.0), &w, 128.0, 0.5)
            })
            .collect();
        (all.len() as f64 / 768.0, all)
    };
    let often = |w: Rules| run(w, &band).0;
    let d = Rules::default();
    let usual = often(d);
    let with = |links: &[[u8; 2]], w: Rules| run(w, &Sketch::new(band.zones(), links)).0;
    let links = [[8, 16], [16, 24]];
    println!("{usual:.2} notes a beat, {:.2} with two lines", with(&links, d));
    for (n, k) in Kind::ALL.iter().enumerate() {
        let mut count = [0; KINDS];
        count[n] = 3;
        println!("  three {k:?}: {:.2}", often(Rules { count, ..d }));
    }
    for hits in [Hits::Shapes, Hits::All] {
        println!("  {hits:?}: {:.2}, without zones {:.2}", often(Rules { hits, ..d }), run(Rules { hits, ..d }, &Sketch::default()).0);
    }
    println!("  spin 0: {:.2}, spin 1: {:.2}", often(Rules { spin: 0.0, ..d }), often(Rules { spin: 1.0, ..d }));
    assert!((1.0..4.0).contains(&usual), "{usual}");
    let (slow, fast) = (often(Rules { speed: 0.25, ..d }), often(Rules { speed: 3.0, ..d }));
    assert!(slow < usual * 0.5 && slow > 0.1 && fast > usual * 1.8, "{slow} {usual} {fast}");
    assert_eq!(often(Rules { count: [0; KINDS], ..d }), 0.0);
    assert_eq!(run(d, &Sketch::default()).0, 0.0);
    let both = |plays| {
        let z = Zone { plays, ..band.zones[0] };
        run(d, &Sketch::new(&[z], &[])).0
    };
    let (i, o, b) = (both(Edge::In), both(Edge::Out), both(Edge::Both));
    assert!((i + o - b).abs() < 1e-9 && (i / o - 1.0).abs() < 0.1, "{i} in, {o} out, {b}");
    assert!(with(&links, d) > usual * 1.2 && with(&links, Rules { answer: Answer::Never, ..d }) == usual);
    assert!(with(&links, Rules { answer: Answer::On, strength: 0.9, ..d }) > with(&links, d));
    assert!((often(Rules { chance: 0.5, ..d }) / usual - 0.5).abs() < 0.1);
    // Notes on the grid, louder further up, and of every corner.
    let (_, all) = run(d, &band);
    let on = |h: &Hit, g: f64| ((h.t / g).round() * g - h.t).abs() < 1e-9;
    assert!(all.iter().all(|h| on(h, 0.25)));
    assert!(run(Rules { grid: Some(1.0 / 3.0), ..d }, &band).1.iter().all(|h| on(h, 1.0 / 3.0)));
    assert!(!run(Rules { quantize: 0.0, ..d }, &band).1.iter().all(|h| on(h, 0.25)));
    assert!(all.iter().any(|h| h.loud < 0.3) && all.iter().any(|h| h.loud > 0.8));
    for k in 0..5 {
        assert!(all.iter().any(|h| h.corner == k));
    }
    let mean = |size| {
        let h = run(Rules { size, ..d }, &band).1;
        h.iter().map(|h| h.size).sum::<f64>() / h.len() as f64
    };
    assert!(mean(0.1) < 0.35 && mean(0.9) > 0.65);
}

/// Shapes stay in the frame and out of each other, keep moving, get everywhere, and do not
/// leap but when the engine says so, under automation of everything that moves them.
#[test]
fn shapes_drift() {
    let mut w = Rules { count: [2, 3, 2, 2, 1, 2], ..lively() };
    let mut b = new(&w, &sketch(), 20.0);
    let (mut a, mut z, mut out) = (Scenery::default(), Scenery::default(), Vec::with_capacity(1 << 15));
    let (mut leaps, mut off, mut count, mut fast, mut steps, mut deep) = (0, 0.0, 0.0, 0.0, 0.0, 0.0f64);
    let mut places = [0u32; 12];
    for i in 1..12_000 {
        b.show(&mut a);
        let t = 20.0 + f64::from(i) * 0.02;
        w.speed = 1.2 + (t * 0.31).sin();
        w.spin = 0.5 + 0.5 * (t * 0.7).sin();
        w.bend = 0.5 + 0.5 * (t * 0.17).sin();
        b.run(&w, true, t, &mut out);
        b.show(&mut z);
        assert!(z.time >= t - 1e-6 && z.time < t + 0.126);
        leaps += u32::from(a.leaps != z.leaps);
        for n in z.all() {
            let (s, was) = (z.shapes[n], a.shapes[n]);
            for p in &corners(Kind::of(n), &s)[..Kind::of(n).corners()] {
                assert!((-0.02..WIDE + 0.02).contains(&p[0]) && (-0.02..1.02).contains(&p[1]), "out of the frame: {p:?}");
            }
            places[(s.p[0] / WIDE * 3.999) as usize + 4 * (s.p[1] * 2.999) as usize] += 1;
            fast += s.v[0].hypot(s.v[1]) / w.speed.max(0.1);
            steps += 1.0;
            for m in z.all().filter(|m| *m < n) {
                // Round ones can be told easily.
                let gap = far(s.p, z.shapes[m].p) - (s.r + z.shapes[m].r) * 0.5;
                deep = deep.min(gap);
            }
            let by = far(s.p, was.p);
            if a.leaps == z.leaps {
                assert!(by < 0.25, "leapt by {by}");
            } else {
                (off, count) = (off + by, count + 1.0);
            }
        }
    }
    let least = f64::from(*places.iter().min().unwrap()) * 12.0 / steps;
    println!("{leaps} arrangements, {:.3} off, speed {:.3}, deepest {deep:.3}, emptiest place {least:.2}", off / count, fast / steps);
    assert!(leaps >= 5 && off / count < 0.1 && deep > -0.02 && least > 0.35);
    assert!((0.08..0.3).contains(&(fast / steps)));
}

/// Left alone, they have all but got to where they have to be when a stretch ends.
#[test]
fn shapes_find_their_places() {
    for (speed, repeat) in KINDS_OF {
        let (mut off, mut turn, mut count) = (0.0, 0.0, 0.0);
        for seed in 0..4 {
            let w = Rules { seed, speed, repeat, ..Rules::default() };
            let mut b = new(&w, &Sketch::default(), 0.0);
            let mut out = Vec::with_capacity(16);
            while b.time() < 200.0 {
                let a = seen(&b);
                b.run(&w, true, b.time() + 1.0 / 32.0, &mut out);
                let z = seen(&b);
                if a.leaps != z.leaps {
                    for n in z.all() {
                        let (p, q) = (a.shapes[n], z.shapes[n]);
                        let by = (p.turn - q.turn).rem_euclid(std::f64::consts::TAU);
                        (off, turn, count) = (off + far(p.p, q.p), turn + by.min(std::f64::consts::TAU - by), count + 1.0);
                    }
                }
            }
        }
        println!("speed {speed}, {repeat:?}: {:.3} and {:.2} off on average", off / count, turn / count);
        assert!(off / count < 0.05 && turn / count < 0.3);
    }
}

/// Two that meet turn each other, and a note goes along a line in the time that shows.
#[test]
fn a_pulse_arrives_when_it_is_heard() {
    let w = Rules { quantize: 0.0, ..Rules::default() };
    let s = Sketch::new(&[Zone { p: [0.42, 0.0], size: [0.36, 1.0], ..Zone::default() }], &[[8, 16]]);
    let mut b = new(&w, &s, 0.0);
    let hits = go(&mut b, &w, 24.0, 0.1);
    let pulses: Vec<_> = seen(&b).pulses.iter().copied().filter(|p| p.loud > 0.0 && p.to < 24.0).collect();
    assert!(pulses.len() > 4);
    for p in &pulses {
        assert!(p.to > p.from && [(8, 16), (16, 8)].contains(&(p.a, p.b)));
        assert!(hits.iter().any(|h| h.shape == p.a && (h.t - p.from).abs() < 1e-6), "{p:?}");
        assert!(hits.iter().any(|h| h.shape == p.b && (h.t - p.to).abs() < 1e-6), "{p:?}");
    }
}

/// What is heard is what is seen: every note has its sound, at its time.
#[test]
fn every_note_is_seen() {
    let w = Rules { quantize: 1.0, ..lively() };
    let mut b = new(&w, &sketch(), 0.0);
    let mut out = Vec::with_capacity(4096);
    for i in 1..400 {
        out.clear();
        b.run(&w, true, f64::from(i) * 0.1, &mut out);
        let s = seen(&b);
        for h in &out {
            let found = s.sounds.iter().any(|x| (x.t - h.t).abs() < 1e-5 && x.shape == h.shape && x.loud == h.loud && (x.corner == h.corner || x.corner == u8::MAX));
            assert!(found, "{h:?}");
        }
    }
}

#[test]
fn an_edge_that_moves_plays_what_it_meets() {
    let w = Rules { speed: 0.1, spin: 0.0, ..Rules::default() };
    let zone = |wide| Sketch::new(&[Zone { p: [0.0, 0.0], size: [wide, 1.0], ..Zone::default() }], &[]);
    let mut b = new(&w, &zone(0.05), 0.0);
    let mut out = Vec::with_capacity(256);
    b.run(&w, true, 0.5, &mut out);
    out.clear();
    b.set_sketch(&zone(WIDE));
    b.run(&w, true, 1.5, &mut out);
    let all: usize = seen(&b).all().map(|i| Kind::of(i).corners()).sum();
    assert!(out.len() >= all - 4 && out.len() <= all, "{} of {all}", out.len());
    // One that is drawn anew does not.
    let mut two = zone(WIDE);
    two.add_zone(Zone { p: [0.0, 0.0], size: [WIDE, 1.0], ..Zone::default() });
    out.clear();
    b.set_sketch(&two);
    b.run(&w, true, 2.0, &mut out);
    assert!(out.is_empty());
}

#[test]
fn drawings_are_put_right() {
    let bad = Zone { p: [f64::NAN, 5.0], size: [9.0, -1.0], octave: 90, channel: 77, ..Zone::default() };
    let mut s = Sketch::new(&[bad; 12], &[[3, 3], [3, 4], [4, 3], [200, 1]]);
    assert_eq!((s.zone_count, s.links()), (8, &[[3, 4]][..]));
    let z = s.zones[0];
    assert!(z.p[0] == 0.0 && z.size == [WIDE, 0.04] && z.p[1] <= 0.96 && (z.octave, z.channel) == (3, 16));
    s.remove_zone(0);
    s.cut(0);
    assert_eq!((s.zone_count, s.link_count, s.linked(3, 4)), (7, 0, None));
    s.sizes[3] = Some(f64::INFINITY);
    s.sizes[4] = Some(7.0);
    s.tidy();
    assert_eq!((s.sizes[3], s.sizes[4]), (None, Some(1.0)));
}

#[test]
fn corners_climb_and_turn_back() {
    let at = |size, step: i32, n| (0..5).map(|k| rung(size, k * step, n)).collect::<Vec<_>>();
    assert_eq!(at(1.0, 2, 20), [0, 2, 4, 6, 8]);
    assert_eq!(at(0.0, 2, 6), [5, 3, 1, 1, 3]);
    assert_eq!(at(1.0, -1, 4), [0, 1, 2, 3, 2]);
    assert_eq!((rung(0.5, 7, 1), rung(0.5, 7, 0)), (0, 0));
}

#[test]
fn shapes_come_and_go() {
    let mut b = Shapes::default();
    b.set_sketch(&sketch());
    let mut w = Rules { count: [1; KINDS], ..Rules::default() };
    b.idle(&w);
    let one = seen(&b);
    assert!(one.all().count() == 6 && one.still && b.still());
    for count in [[8; KINDS], [0, 8, 0, 0, 0, 1], [0; KINDS], [3, 2, 1, 1, 2, 3]] {
        w.count = count;
        b.idle(&w);
        let s = seen(&b);
        assert_eq!(s.count, count);
        for i in s.all() {
            for j in s.all().filter(|j| *j < i) {
                let (p, q) = (s.shapes[i], s.shapes[j]);
                assert!(far(p.p, q.p) > (p.r + q.r) * 0.95, "{count:?}: {i} {j}");
            }
        }
    }
    // The first ones are who they were.
    assert!((0..KINDS).all(|k| seen(&b).shapes[k * EACH].size == one.shapes[k * EACH].size));
    b.seek(&w, 3.0, 0);
    let mut out = Vec::with_capacity(8192);
    for i in 0..600 {
        w.count = std::array::from_fn(|k| (i / 3 * (k + 3)) % 9);
        let mut s = sketch();
        s.sizes[i % MOST] = Some(0.3);
        if i % 4 == 0 {
            s.remove_zone(0);
        }
        b.set_sketch(&s);
        b.run(&w, i % 3 > 0, 3.0 + 0.1 * (i + 1) as f64, &mut out);
        match i % 7 {
            0 => b.touch(&w, Touch::Carry { shape: i % 60, to: [0.5, 0.9] }),
            2 => b.touch(&w, Touch::LetGo),
            4 => b.touch(&w, Touch::Tap(i % 50)),
            _ => {}
        }
    }
    assert!(out.iter().all(|h| h.t.is_finite()) && seen(&b).shapes.iter().all(|s| s.p[0].is_finite() && s.turn.is_finite()));
}

#[test]
fn the_most_there_can_be() {
    let mut s = sketch();
    for i in 0..64u8 {
        s.link(i % 48, (i * 7 + 5) % 48);
    }
    let w = Rules { count: [EACH; KINDS], speed: 4.0, spin: 1.0, size: 1.0, quantize: 0.0, strength: 1.0, ..lively() };
    let mut b = Shapes::default();
    b.set_sketch(&s);
    let t = std::time::Instant::now();
    b.seek(&w, 1007.9, 0);
    println!("jump: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = std::time::Instant::now();
    new(&Rules::default(), &sketch(), 1007.9);
    println!("as a rule: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    let (t, mut out) = (std::time::Instant::now(), Vec::with_capacity(1 << 17));
    for i in 1..5000 {
        b.run(&w, true, 1007.9 + f64::from(i) * 0.0053, &mut out);
    }
    println!("{:.1} us a block, {:.0} notes a beat", t.elapsed().as_secs_f64() * 1e6 / 5000.0, out.len() as f64 / 26.5);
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
        let s = Settings { mode: Mode::Shapes, ..s };
        let mut seq = Sequencer::default();
        seq.set_sketch(&sketch());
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
    fn touch(&mut self, t: Touch) {
        let s = self.s;
        self.seq.touch_shapes(&s, t);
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
    let s = Settings { scale: 0b1010_1011_0101, kind_channels: [2, 5, 5, 5, 5, 2], shapes: lively(), ..Settings::default() };
    let mut h = Host::new(s);
    h.run(48_000 * 20, 333, &[]);
    assert!(!h.seq.shapes().still());
    h.playing = false;
    h.run(48_000 * 10, 512, &[]);
    let e = h.take();
    assert!(hanging(&e).is_empty());
    let on = ons(&e);
    assert!(on.len() > 60 && on.iter().all(|e| 0b1010_1011_0101 & 1 << (e.key % 12) != 0));
    assert!(on.iter().any(|e| e.channel == 2) && on.iter().any(|e| e.channel == 5));
    assert!(on.iter().all(|e| [2, 5].contains(&e.channel) && (s.vel_min..=s.vel_max).contains(&e.velocity)));
    assert!(on.iter().map(|e| e.key).collect::<HashSet<_>>().len() > 5);
    assert!(on.iter().any(|e| e.frame >= 48_000 * 20) && h.seq.shapes().still());
    let there = seen(h.seq.shapes());
    h.run(48_000 * 4, 512, &[]);
    assert!(h.take().is_empty() && seen(h.seq.shapes()).shapes == there.shapes);
    // Or it stands still at once.
    h.s.tails = false;
    h.playing = true;
    h.run(48_000 * 4, 512, &[]);
    h.playing = false;
    h.take();
    h.run(512, 512, &[]);
    assert!(h.seq.shapes().still() && h.take().iter().all(|e| e.velocity == 0));
    // But not when it was thrown by hand.
    h.touch(Touch::Carry { shape: 8, to: [0.1, 0.1] });
    h.run(4800, 512, &[]);
    h.touch(Touch::LetGo);
    h.run(512, 512, &[]);
    assert!(!h.seq.shapes().still());
    h.run(48_000 * 10, 512, &[]);
    assert!(h.seq.shapes().still() && hanging(&h.take()).is_empty());
}

/// What still sounds after a stop does not depend on the blocks either.
#[test]
fn after_a_stop_blocks_change_nothing() {
    for seed in 0..12 {
        let play = |block| {
            let mut h = Host::new(Settings { shapes: Rules { seed, quantize: 0.0, count: [3; KINDS], ..lively() }, ..Settings::default() });
            h.run(48_000, block, &[]);
            h.playing = false;
            h.run(48_000 * 6, block, &[]);
            let mut e: Vec<_> = h.take().iter().map(|e| (e.channel, e.key, e.frame, e.velocity)).collect();
            e.sort_unstable();
            e
        };
        let a = play(4000);
        assert!(a.iter().filter(|e| e.3 > 0 && e.2 > 48_000).count() > 2);
        for block in [32, 1000] {
            let b = play(block);
            assert_eq!(a.len(), b.len());
            for (x, y) in a.iter().zip(&b) {
                assert!((x.0, x.1, x.3) == (y.0, y.1, y.3) && x.2.abs_diff(y.2) <= 1, "seed {seed}, blocks of {block}: {x:?} {y:?}");
            }
        }
    }
}

#[test]
fn by_hand_while_nothing_runs() {
    let mut h = Host::new(Settings::default());
    h.playing = false;
    h.run(48_000, 512, &[]);
    assert!(h.take().is_empty());
    // Struck, at once; and what it is linked with answers, but not on and on.
    h.touch(Touch::Tap(8));
    h.run(48_000 * 3, 512, &[]);
    let e = h.take();
    assert!(ons(&e).len() == 3 && ons(&e)[0].frame == 48_000 && hanging(&e).is_empty(), "{:?}", ons(&e));
    assert!(h.seq.shapes().still());
    // One pulled through a zone plays, whatever the seed.
    for x in [0.1, 1.1] {
        h.touch(Touch::Carry { shape: 8, to: [x, 0.8] });
        h.run(48_000 * 2, 512, &[]);
    }
    assert_eq!(seen(h.seq.shapes()).hand, Some(8));
    h.touch(Touch::LetGo);
    h.run(48_000 * 10, 512, &[]);
    let e = h.take();
    assert!(ons(&e).len() >= 3 && hanging(&e).is_empty() && h.seq.shapes().still());
    // What is not there cannot be touched.
    h.touch(Touch::Tap(7));
    h.touch(Touch::Tap(77));
    h.touch(Touch::Carry { shape: 47, to: [0.0; 2] });
    h.run(48_000, 512, &[]);
    assert!(h.take().is_empty() && h.seq.shapes().still());
}

#[test]
fn a_zone_has_a_voice_of_its_own() {
    let band = Zone { p: [0.42, 0.0], size: [0.36, 1.0], ..Zone::default() };
    let play = |z: Zone| {
        let mut h = Host::new(Settings::default());
        h.seq.set_sketch(&Sketch::new(&[z], &[]));
        h.run(48_000 * 10, 512, &[]);
        ons(&h.take())
    };
    let (a, b) = (play(band), play(Zone { octave: 1, channel: 9, ..band }));
    assert!(a.len() > 5 && a.len() == b.len());
    assert!(a.iter().zip(&b).all(|(a, b)| a.frame == b.frame && a.key + 12 == b.key && (a.channel, b.channel) == (0, 8)));
}

#[test]
fn a_key_lets_them_drift() {
    let mut h = Host::new(Settings { keyboard: true, retrigger: true, shapes: lively(), ..Settings::default() });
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
