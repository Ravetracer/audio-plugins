//! The bowls, by themselves and through the sequencer.

use std::collections::HashSet;

use harpulse_engine::bowls::{Bowls, Hit, MOST, POOLS, Rings, Rules, Scenery, Touch};
use harpulse_engine::seq::{Clock, Event, Input, Mode, Output, Sequencer, Settings};

fn lively() -> Rules {
    Rules { seed: 3, pools: 2, count: [12, 9, 5, 5, 5], swirls: 4, quantize: 0.4, rim: true, ..Rules::default() }
}

fn go(b: &mut Bowls, w: &Rules, to: f64, step: f64) -> Vec<Hit> {
    let mut out = Vec::with_capacity(100_000);
    while b.time() < to {
        let t = (b.time() + step).min(to);
        b.run(w, true, t, &mut out);
    }
    out
}

fn play(w: &Rules, from: f64, to: f64, step: f64) -> Vec<Hit> {
    let mut b = Bowls::default();
    b.seek(w, from, 1);
    go(&mut b, w, to, step)
}

fn same(a: &[Hit], b: &[Hit], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    for (x, y) in a.iter().zip(b) {
        // One a hair before a block's edge is played at the edge.
        assert!((x.t - y.t).abs() < 2e-6 && x.size == y.size && x.loud == y.loud && x.pool == y.pool, "{what}: {x:?} {y:?}");
    }
}

fn seen(b: &Bowls) -> Scenery {
    let mut s = Scenery::default();
    b.show(&mut s);
    s
}

const KINDS: [(f64, Option<u16>); 6] = [(1.0, None), (0.3, None), (2.0, None), (1.0, Some(4)), (1.0, Some(16)), (0.3, Some(8))];

#[test]
fn block_sizes_change_nothing() {
    for (current, repeat) in KINDS {
        let w = Rules { current, repeat, ..lively() };
        let a = play(&w, 0.0, 70.0, 0.25);
        assert!(a.len() > 60, "{}", a.len());
        assert!(a.windows(2).all(|h| h[0].t <= h[1].t));
        for step in [0.0107, 0.333, 3.0] {
            same(&a, &play(&w, 0.0, 70.0, step), &format!("current {current}, {repeat:?}, blocks of {step}"));
        }
    }
}

#[test]
fn every_place_in_the_song_plays_the_same() {
    for (current, repeat) in KINDS {
        let w = Rules { current, repeat, ..lively() };
        let all = play(&w, 0.0, 150.0, 0.1);
        for from in [0.0, 5.0, 17.3, 32.0, 63.99, 66.0, 128.0, 130.01] {
            let later: Vec<_> = all.iter().filter(|h| h.t >= from - 1e-6).copied().collect();
            same(&later, &play(&w, from, 150.0, 0.1), &format!("current {current}, {repeat:?} from {from}"));
        }
    }
}

#[test]
fn it_repeats_and_dice_do_not() {
    let w = Rules { repeat: Some(8), ..lively() };
    let all = play(&w, 0.0, 32.0, 0.1);
    let part = |n: f64| all.iter().filter(|h| (n * 8.0 - 1e-6..n * 8.0 + 8.0 - 1e-6).contains(&h.t)).collect::<Vec<_>>();
    let (a, b) = (part(1.0), part(2.0));
    assert!(a.len() > 10 && a.len() == b.len());
    assert!(a.iter().zip(&b).all(|(x, y)| (x.t + 8.0 - y.t).abs() < 1e-9 && x.size == y.size));
    assert!(a.iter().zip(&b).any(|(x, y)| x.dice[0] != y.dice[0]));
}

#[test]
fn seeds_and_starts_differ() {
    let count = |w: &Rules, salt| {
        let mut b = Bowls::default();
        b.seek(w, 0.0, salt);
        go(&mut b, w, 16.0, 0.1).iter().map(|h| h.size.to_bits()).collect::<Vec<_>>()
    };
    let w = lively();
    assert_eq!(count(&w, 1), count(&w, 2));
    assert_ne!(count(&w, 1), count(&Rules { seed: 1, ..w }, 1));
    let fresh = Rules { fresh: true, ..w };
    assert_ne!(count(&fresh, 1), count(&fresh, 2));
    // Rolled while they float: from then on it is the other one's water.
    let mut b = Bowls::default();
    b.seek(&w, 0.0, 0);
    go(&mut b, &w, 10.0, 0.1);
    let new = Rules { seed: 9, ..w };
    same(&go(&mut b, &new, 40.0, 0.1), &play(&new, 10.0, 40.0, 0.1), "another seed");
}

/// Settings mean what they say.
#[test]
fn how_many_and_how_loud() {
    let run = |w: Rules| {
        let all: Vec<_> = (0..4).flat_map(|seed| play(&Rules { seed, ..w }, 0.0, 128.0, 0.5)).collect();
        (all.len() as f64 / 512.0, all)
    };
    let d = Rules::default();
    let often = |w: Rules| run(w).0;
    let usual = often(d);
    println!("{usual:.2} notes a beat");
    assert!((2.0..6.0).contains(&usual), "{usual}");
    let (slow, fast) = (often(Rules { current: 0.25, ..d }), often(Rules { current: 3.0, ..d }));
    assert!(slow < usual * 0.5 && slow > 0.2 && fast > usual * 1.8, "{slow} {usual} {fast}");
    let few = often(Rules { count: [4; 5], ..d });
    assert!(few < usual * 0.5, "{few}");
    assert!(often(Rules { attraction: 0.0, ..d }) < often(Rules { attraction: 0.8, ..d }) * 0.6);
    // A bowl alone is silent, unless the rim is hard.
    let alone = Rules { count: [1; 5], ..d };
    assert_eq!(often(alone), 0.0);
    assert!(often(Rules { rim: true, swirls: 5, wander: 1.0, current: 2.0, ..alone }) > 0.02);
    // The two of a pair, or one of them.
    let pairs = |rings| {
        // Several at one moment come in the order of their notes.
        let mut h = run(Rules { rings, ..d }).1;
        h.sort_by(|a, b| a.dice[0].total_cmp(&b.dice[0]));
        h
    };
    let (both, small, big) = (pairs(Rings::Both), pairs(Rings::Smaller), pairs(Rings::Bigger));
    assert!(small.len() == big.len() && both.len() == 2 * small.len());
    assert!(small.iter().zip(&big).all(|(a, b)| a.t == b.t && a.size <= b.size && a.dice == b.dice));
    let mean = |h: &[Hit]| h.iter().map(|h| h.size).sum::<f64>() / h.len() as f64;
    assert!(mean(&run(Rules { size: 0.1, ..d }).1) < 0.35 && mean(&run(Rules { size: 0.9, ..d }).1) > 0.65);
    // Notes on the grid, and of every loudness.
    let on = |h: &Hit, g: f64| ((h.t / g).round() * g - h.t).abs() < 1e-9;
    assert!(both.iter().all(|h| on(h, 0.25)));
    assert!(run(Rules { grid: Some(1.0 / 3.0), ..d }).1.iter().all(|h| on(h, 1.0 / 3.0)));
    assert!(!run(Rules { quantize: 0.0, ..d }).1.iter().all(|h| on(h, 0.25)));
    assert!(both.iter().any(|h| h.loud < 0.3) && both.iter().any(|h| h.loud > 0.8));
}

/// The middle does not stay empty, and the rim is no place to rest.
#[test]
fn they_are_all_over_the_pool() {
    for swirls in [1, 2, 3, 5, 8] {
        let (mut mean, mut out, mut mid, mut n) = (0.0, 0.0, 0.0, 0.0);
        for seed in 0..5 {
            let w = Rules { seed, swirls, ..Rules::default() };
            let (mut b, mut hits) = (Bowls::default(), Vec::with_capacity(4096));
            b.seek(&w, 0.0, 0);
            while b.time() < 160.0 {
                b.run(&w, true, b.time() + 0.25, &mut hits);
                for p in &seen(&b).bowls[0][..w.count[0]] {
                    let far = p.p[0].hypot(p.p[1]) / (1.0 - p.r);
                    (mean, n) = (mean + far, n + 1.0);
                    out += f64::from(u8::from(far > 0.85));
                    mid += f64::from(u8::from(far < 0.5));
                }
            }
        }
        println!("{swirls} swirls: {:.2} from the middle, {:.0} % at the rim, {:.0} % in the middle", mean / n, out / n * 100.0, mid / n * 100.0);
        assert!(mean / n < 0.76 && out / n < 0.4 && mid / n > 0.1, "{swirls} swirls");
    }
}

#[test]
fn sorted_pools_have_registers() {
    let w = Rules { pools: 3, count: [9; 5], sorted: true, ..Rules::default() };
    let h = play(&w, 0.0, 64.0, 0.5);
    for n in 0..3u8 {
        let low = f64::from(2 - n) / 3.0;
        let of: Vec<_> = h.iter().filter(|h| h.pool == n).collect();
        assert!(of.len() > 20 && of.iter().all(|h| (low..=low + 1.0 / 3.0).contains(&h.size)), "pool {n}");
    }
    assert!(h.iter().all(|h| h.pool < 3));
}

/// Bowls stay in their pools and out of each other, and where they are does not leap but
/// when the engine says so, under automation of everything that moves them.
#[test]
fn bowls_float() {
    let mut w = Rules { pools: 2, count: [16, 10, 1, 1, 1], ..lively() };
    let mut b = Bowls::default();
    b.seek(&w, 20.0, 0);
    let (mut a, mut z, mut out) = (Scenery::default(), Scenery::default(), Vec::with_capacity(1 << 14));
    let (mut leaps, mut far, mut count) = (0, 0.0, 0.0);
    for i in 1..8000 {
        b.show(&mut a);
        let t = 20.0 + f64::from(i) * 0.02;
        w.current = 1.2 + (t * 0.31).sin();
        w.wander = 0.5 + 0.5 * (t * 0.7).sin();
        w.attraction = 0.5 + 0.5 * (t * 0.17).sin();
        match i % 900 {
            0 => b.touch(&w, Touch::Splash { pool: 0, at: [0.1, 0.2] }),
            300 => b.touch(&w, Touch::Stir { pool: 1, at: [0.0, -0.3], by: [0.4, 0.1] }),
            _ => {}
        }
        b.run(&w, true, t, &mut out);
        b.show(&mut z);
        assert!(z.time >= t - 1e-6 && z.time < t + 0.126);
        leaps += u32::from(a.leaps != z.leaps);
        for n in 0..2 {
            for (i, p) in z.bowls[n][..z.count[n]].iter().enumerate() {
                assert!(p.p[0].hypot(p.p[1]) <= 1.0 - p.r + 0.03, "out of the pool: {p:?}");
                for q in &z.bowls[n][..i] {
                    let gap = (p.p[0] - q.p[0]).hypot(p.p[1] - q.p[1]) - p.r - q.r;
                    assert!(gap > -0.12, "{gap}");
                }
                let was = a.bowls[n][i];
                let by = (p.p[0] - was.p[0]).hypot(p.p[1] - was.p[1]);
                if a.leaps == z.leaps {
                    assert!(by < 0.35, "leapt by {by}");
                } else {
                    (far, count) = (far + by, count + 1.0);
                }
            }
        }
    }
    println!("{leaps} new arrangements, {:.3} off on average", far / count);
    assert!(leaps >= 5 && far / count < 0.3);
}

/// Left alone, they have all but got to where they have to be when a stretch ends.
#[test]
fn bowls_find_their_places() {
    for (current, repeat) in KINDS {
        let (mut far, mut count) = (0.0, 0.0);
        for seed in 0..4 {
            let w = Rules { seed, current, repeat, ..Rules::default() };
            let mut b = Bowls::default();
            b.seek(&w, 0.0, 0);
            let mut out = Vec::with_capacity(1 << 14);
            while b.time() < 200.0 {
                let a = seen(&b);
                b.run(&w, true, b.time() + 1.0 / 32.0, &mut out);
                let z = seen(&b);
                if a.leaps != z.leaps {
                    for (p, q) in a.bowls[0].iter().zip(&z.bowls[0]).take(z.count[0]) {
                        (far, count) = (far + (p.p[0] - q.p[0]).hypot(p.p[1] - q.p[1]), count + 1.0);
                    }
                }
            }
        }
        println!("current {current}, {repeat:?}: {:.3} off on average", far / count);
        assert!(far / count < 0.08);
    }
}

#[test]
fn bowls_come_and_go() {
    let mut b = Bowls::default();
    let mut w = Rules { count: [3; 5], ..Rules::default() };
    b.idle(&w);
    let one = seen(&b);
    assert!(one.count == [3, 0, 0, 0, 0] && one.still && b.still());
    for (pools, count) in [(1, 24), (5, 24), (2, 1), (4, 9)] {
        w = Rules { pools, count: [count; 5], ..w };
        b.idle(&w);
        let s = seen(&b);
        assert!(s.pools == pools && (0..POOLS).all(|n| s.count[n] == if n < pools { count } else { 0 }));
        for n in 0..pools {
            for i in 0..count {
                for j in 0..i {
                    let (p, q) = (s.bowls[n][i], s.bowls[n][j]);
                    assert!((p.p[0] - q.p[0]).hypot(p.p[1] - q.p[1]) > (p.r + q.r) * 0.97, "{pools} pools of {count}");
                }
            }
        }
    }
    // The first ones are who they were.
    assert!((0..3).all(|i| seen(&b).bowls[0][i].size == one.bowls[0][i].size));
    b.seek(&w, 3.0, 0);
    let mut out = Vec::with_capacity(4096);
    for i in 0..400 {
        w.pools = 1 + i % 5;
        w.count = [1 + (i * 7) % MOST; 5];
        w.swirls = 1 + i % 8;
        b.run(&w, i % 3 > 0, 3.0 + 0.1 * (i + 1) as f64, &mut out);
        if i % 5 == 0 {
            b.touch(&w, Touch::Carry { pool: i % 6, bowl: i % 25, to: [0.5, 0.9] });
        }
    }
}

#[test]
fn the_most_there_can_be() {
    let w = Rules { pools: 5, count: [MOST; 5], swirls: 8, current: 4.0, size: 1.0, rim: true, quantize: 0.0, ..Rules::default() };
    let mut b = Bowls::default();
    let t = std::time::Instant::now();
    b.seek(&w, 1007.9, 0);
    println!("jump: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    let usual = Rules::default();
    let t = std::time::Instant::now();
    Bowls::default().seek(&usual, 1007.9, 0);
    println!("as a rule: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    let (t, mut out) = (std::time::Instant::now(), Vec::with_capacity(1 << 16));
    for i in 1..5000 {
        b.run(&w, true, 1007.9 + f64::from(i) * 0.0053, &mut out);
    }
    println!("{:.1} us a block", t.elapsed().as_secs_f64() * 1e6 / 5000.0);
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
        let s = Settings { mode: Mode::Bowls, ..s };
        Self { seq: Sequencer::default(), s, playing: true, beat: 0.0, frame: 0, got: Vec::new() }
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
        self.seq.touch_bowls(&s, t);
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
    let s = Settings { scale: 0b1010_1011_0101, pool_channels: [2, 5, 0, 0, 0], bowls: lively(), ..Settings::default() };
    let mut h = Host::new(s);
    h.run(48_000 * 20, 333, &[]);
    assert!(!h.seq.bowls().still());
    h.playing = false;
    h.run(48_000 * 10, 512, &[]);
    let e = h.take();
    assert!(hanging(&e).is_empty());
    let on = ons(&e);
    assert!(on.len() > 60 && on.iter().all(|e| 0b1010_1011_0101 & 1 << (e.key % 12) != 0));
    assert!(on.iter().any(|e| e.channel == 2) && on.iter().any(|e| e.channel == 5));
    assert!(on.iter().all(|e| [2, 5].contains(&e.channel) && (s.vel_min..=s.vel_max).contains(&e.velocity)));
    assert!(on.iter().map(|e| e.key).collect::<HashSet<_>>().len() > 5);
    // Once stopped the water calms down, and what still meets is heard.
    assert!(on.iter().any(|e| e.frame >= 48_000 * 20));
    assert!(h.seq.bowls().still(), "never at rest");
    let there = seen(h.seq.bowls());
    h.run(48_000 * 4, 512, &[]);
    assert!(h.take().is_empty() && seen(h.seq.bowls()).bowls == there.bowls);
    // Or it stands still at once.
    h.s.tails = false;
    h.playing = true;
    h.run(48_000 * 4, 512, &[]);
    h.playing = false;
    h.take();
    h.run(512, 512, &[]);
    assert!(h.seq.bowls().still() && h.take().iter().all(|e| e.velocity == 0));
    // But not when it was moved by hand.
    h.touch(Touch::Splash { pool: 0, at: [0.0, 0.0] });
    h.run(512, 512, &[]);
    assert!(!h.seq.bowls().still());
    h.run(48_000 * 10, 512, &[]);
    assert!(h.seq.bowls().still() && hanging(&h.take()).is_empty());
}

/// What still clinks after a stop does not depend on the blocks either, down to where a
/// key that sounds twice ends for the first time.
#[test]
fn after_a_stop_blocks_change_nothing() {
    for seed in 0..12 {
        let play = |block| {
            let mut h = Host::new(Settings { bowls: Rules { seed, quantize: 0.0, count: [16; 5], ..lively() }, ..Settings::default() });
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
    let there = seen(h.seq.bowls());
    let mut by_size: Vec<_> = (0..there.count[0]).collect();
    by_size.sort_by(|a, b| there.bowls[0][*a].size.total_cmp(&there.bowls[0][*b].size));
    let (small, big) = (by_size[0], by_size[by_size.len() - 1]);
    // Struck, at once: the small one is the high one.
    h.touch(Touch::Tap { pool: 0, bowl: small });
    h.run(256, 256, &[]);
    h.touch(Touch::Tap { pool: 0, bowl: big });
    h.run(48_000, 512, &[]);
    let e = h.take();
    let on = ons(&e);
    assert!(on.len() == 2 && on[0].key > on[1].key && hanging(&e).is_empty(), "{on:?}");
    assert!(on[1].frame - on[0].frame == 256);
    // One taken by hand to another: they clink, whatever the seed.
    let to = seen(h.seq.bowls()).bowls[0][big].p;
    h.touch(Touch::Carry { pool: 0, bowl: small, to });
    h.run(48_000 * 3, 512, &[]);
    assert_eq!(seen(h.seq.bowls()).hand, Some((0, small)));
    h.touch(Touch::LetGo);
    h.run(48_000 * 12, 512, &[]);
    let e = h.take();
    assert!(ons(&e).len() >= 2 && hanging(&e).is_empty() && h.seq.bowls().still());
    // What is not there cannot be touched.
    h.touch(Touch::Tap { pool: 3, bowl: 0 });
    h.touch(Touch::Tap { pool: 0, bowl: 23 });
    h.touch(Touch::Stir { pool: 9, at: [0.0; 2], by: [1.0; 2] });
    h.run(48_000, 512, &[]);
    assert!(h.take().is_empty() && h.seq.bowls().still());
}

#[test]
fn a_key_lets_them_float() {
    let mut h = Host::new(Settings { keyboard: true, retrigger: true, bowls: lively(), ..Settings::default() });
    h.playing = false;
    h.run(48_000, 256, &[]);
    assert!(h.take().is_empty());
    let key = |frame, velocity| Input { frame, key: 65, velocity };
    h.run(96_000, 256, &[key(100, 90)]);
    let a = h.take();
    h.run(48_000 * 10, 256, &[key(100, 0)]);
    let late = h.take();
    assert!(hanging(&[a.clone(), late].concat()).is_empty());
    assert!(a.iter().all(|e| e.key >= 65) && ons(&a).len() > 5);
    // The same again with the next key.
    let from = h.frame;
    h.run(96_000, 256, &[key(100, 90)]);
    let first = |e: &[Event], from: usize| ons(e).iter().map(|e| (e.frame - from, e.key)).collect::<Vec<_>>();
    assert_eq!(first(&a, 48_000), first(&h.take(), from));
}
