//! The snow, by itself and through the sequencer.

use std::collections::HashSet;

use harpulse_engine::seq::{Clock, Event, Input, Mode, Output, Sequencer, Settings};
use harpulse_engine::snow::{COLUMNS, DEEPEST, Hit, MAX_FLAKES, Plough, Scenery, Snow, Touch, Weather};

fn windy() -> Weather {
    Weather { seed: 3, rate: 3.0, wind: 0.8, gusts: 0.7, quantize: 0.3, flutter: 1.0, ..Weather::default() }
}

fn go(s: &mut Snow, w: &Weather, to: f64, step: f64) -> Vec<Hit> {
    let mut out = Vec::with_capacity(100_000);
    while s.time() < to {
        let t = (s.time() + step).min(to);
        s.run(w, true, t, &mut out);
    }
    out
}

fn play(w: &Weather, from: f64, to: f64, step: f64) -> Vec<Hit> {
    let mut s = Snow::default();
    s.seek(w, from, 1);
    go(&mut s, w, to, step)
}

fn same(a: &[Hit], b: &[Hit], near: f64, what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    for (x, y) in a.iter().zip(b) {
        assert!(
            (x.t - y.t).abs() < 1e-9 && x.size == y.size && x.plough == y.plough && (x.loud - y.loud).abs() < near,
            "{what}: {x:?} {y:?}"
        );
    }
}

fn depth(s: &Snow) -> Vec<f32> {
    let mut v = Scenery::default();
    s.show(&mut v);
    v.depth.to_vec()
}

#[test]
fn block_sizes_change_nothing() {
    for plough in [Plough::Never, Plough::Chance, Plough::Every(8)] {
        let w = Weather { plough, ..windy() };
        let a = play(&w, 0.0, 100.0, 0.25);
        assert!(a.len() > 200, "{}", a.len());
        for step in [0.0107, 0.333, 3.0] {
            same(&a, &play(&w, 0.0, 100.0, step), 1e-9, &format!("{plough:?}, blocks of {step}"));
        }
    }
}

#[test]
fn every_place_in_the_song_plays_the_same() {
    for plough in [Plough::Never, Plough::Chance, Plough::Every(8), Plough::Every(64)] {
        for w in [Weather { plough, ..windy() }, Weather { plough, time: 8.0, repeat: Some(4), ..Weather::default() }] {
            let all = play(&w, 0.0, 420.0, 0.1);
            for from in [0.0, 5.0, 17.3, 66.0, 130.01, 300.0, 398.7] {
                let later: Vec<_> = all.iter().filter(|h| h.t >= from - 1e-6).copied().collect();
                // Without a plough, snow from very long ago has settled all but completely.
                same(&later, &play(&w, from, 420.0, 0.1), 2e-3, &format!("{plough:?} from {from}"));
            }
        }
    }
}

#[test]
fn snow_piles_up_and_the_plough_clears_it() {
    let w = Weather { plough: Plough::Every(32), plays: true, ..Weather::default() };
    let mut s = Snow::default();
    s.seek(&w, 0.0, 0);
    let before = go(&mut s, &w, 31.99, 0.01);
    let deep = depth(&s);
    let (most, mean) = (deep.iter().copied().fold(0.0, f32::max), deep.iter().sum::<f32>() / COLUMNS as f32);
    println!("after 32 beats: {mean:.3} deep, {most:.3} at most");
    assert!(before.iter().all(|h| !h.plough) && mean > 0.03 && most > 1.5 * mean, "{mean} {most}");
    let run = go(&mut s, &w, 36.0, 0.01);
    let struck: Vec<_> = run.iter().filter(|h| h.plough).collect();
    assert!((12..=16).contains(&struck.len()), "{}", struck.len());
    // Evenly, over four beats.
    assert!(struck.iter().all(|h| (h.t * 4.0 - (h.t * 4.0).round()).abs() < 1e-9 && (32.0..36.0).contains(&h.t)));
    let after = depth(&s).iter().sum::<f32>() / COLUMNS as f32;
    assert!(after < mean * 0.4, "{mean} {after}");
    // What falls behind it stays.
    go(&mut s, &w, 45.0, 0.01);
    assert!(depth(&s).iter().sum::<f32>() / COLUMNS as f32 > after);
}

#[test]
fn deep_snow_muffles() {
    let loud = |muffle: f64| {
        let w = Weather { muffle, plough: Plough::Never, ..Weather::default() };
        let h = play(&w, 0.0, 200.0, 0.1);
        h.iter().filter(|h| h.t > 60.0).map(|h| h.loud).sum::<f64>()
    };
    let (none, full) = (loud(0.0), loud(1.0));
    println!("muffled to {:.2}", full / none);
    assert!(full < 0.75 * none && full > 0.2 * none);
}

#[test]
fn it_repeats_and_dice_do_not() {
    let w = Weather { repeat: Some(8), plough: Plough::Never, ..windy() };
    let all = play(&w, 0.0, 32.0, 0.1);
    let part = |n: f64| all.iter().filter(|h| (n * 8.0 - 1e-6..n * 8.0 + 8.0 - 1e-6).contains(&h.t)).collect::<Vec<_>>();
    let (a, b) = (part(1.0), part(2.0));
    assert!(a.len() > 10 && a.len() == b.len());
    assert!(a.iter().zip(&b).all(|(x, y)| (x.t + 8.0 - y.t).abs() < 1e-9 && x.size == y.size));
    assert!(a.iter().zip(&b).any(|(x, y)| x.dice[0] != y.dice[0]));
}

#[test]
fn seeds_and_starts_differ() {
    let count = |w: &Weather, salt| {
        let mut s = Snow::default();
        s.seek(w, 0.0, salt);
        go(&mut s, w, 16.0, 0.1).iter().map(|h| h.size.to_bits()).collect::<Vec<_>>()
    };
    let w = Weather::default();
    assert_eq!(count(&w, 1), count(&w, 2));
    assert_ne!(count(&w, 1), count(&Weather { seed: 1, ..w }, 1));
    let fresh = Weather { fresh: true, ..w };
    assert_ne!(count(&fresh, 1), count(&fresh, 2));
    // Rolled while it snows: from then on it is the other one's snow.
    let mut s = Snow::default();
    s.seek(&w, 0.0, 0);
    go(&mut s, &w, 10.0, 0.1);
    let new = Weather { seed: 9, ..w };
    same(&go(&mut s, &new, 40.0, 0.1), &play(&new, 10.0, 40.0, 0.1), 1e-9, "another seed");
}

/// Settings mean what they say, on average.
#[test]
fn how_much_and_how_big() {
    let run = |w: Weather| play(&Weather { plough: Plough::Never, ..w }, 0.0, 400.0, 0.5);
    for rate in [0.25, 2.0, 8.0] {
        for gusts in [0.0, 1.0] {
            let n = run(Weather { rate, gusts, ..Weather::default() }).len() as f64 / 400.0;
            assert!((n / rate - 1.0).abs() < 0.25, "{rate} a beat, gusts {gusts}: {n}");
        }
    }
    let size = |size: f64| {
        let h = run(Weather { size, ..Weather::default() });
        h.iter().map(|h| h.size).sum::<f64>() / h.len() as f64
    };
    let (small, even, big) = (size(0.0), size(0.5), size(1.0));
    assert!(small < 0.3 && (even - 0.5).abs() < 0.05 && big > 0.7, "{small} {even} {big}");
    // Notes on the grid.
    let on = |h: &Hit, g: f64| ((h.t / g).round() * g - h.t).abs() < 1e-9;
    assert!(run(Weather::default()).iter().all(|h| on(h, 0.25)));
    assert!(run(Weather { grid: Some(1.0 / 3.0), ..Weather::default() }).iter().all(|h| on(h, 1.0 / 3.0)));
    assert!(!run(Weather { quantize: 0.0, ..Weather::default() }).iter().all(|h| on(h, 0.25)));
}

#[test]
fn flakes_move_without_a_leap() {
    // Under automation of everything that moves them.
    let mut w = Weather { rate: 4.0, plough: Plough::Every(8), ..windy() };
    let mut s = Snow::default();
    s.seek(&w, 20.0, 0);
    let (mut a, mut b, mut out) = (Scenery::default(), Scenery::default(), Vec::with_capacity(1 << 14));
    let mut seen = 0;
    for i in 1..8000 {
        s.show(&mut a);
        let t = 20.0 + f64::from(i) * 0.01;
        w.wind = (t * 0.7).sin();
        w.fall = 1.0 + 0.5 * (t * 0.31).sin();
        if i % 900 == 0 {
            s.touch(&w, Touch::Blow(0.3));
        }
        s.run(&w, true, t, &mut out);
        s.show(&mut b);
        for f in &b.flakes {
            assert!((0.0..=1.0).contains(&f.down(b.time)) && f.land >= b.time - 1e-5);
            let Some(was) = a.flakes.iter().find(|g| g.born == f.born && g.size == f.size) else {
                // New ones come in at the top.
                assert!(f.down(b.time) < 0.05, "{f:?}");
                continue;
            };
            let across = (f.across(b.time, 0.0) - was.across(a.time, 0.0)).abs();
            assert!(across < 0.02 || across > 1.0, "{across}");
            let down = f.down(b.time) - was.down(a.time);
            assert!((-1e-9..0.03).contains(&down), "{down}");
            seen += 1;
        }
    }
    assert!(seen > 10_000);
}

#[test]
fn the_most_there_can_be() {
    let w = Weather {
        rate: 8.0,
        fall: 0.5,
        spread: 1.0,
        gusts: 1.0,
        size: 1.0,
        flutter: 1.0,
        plough: Plough::Never,
        ..Weather::default()
    };
    let mut s = Snow::default();
    let mut v = Scenery::default();
    let t = std::time::Instant::now();
    s.seek(&w, 1000.0, 0);
    println!("jump: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut most = 0;
    let t = std::time::Instant::now();
    for i in 1..20_000 {
        s.run(&w, true, 1000.0 + f64::from(i) * 0.0053, &mut Vec::with_capacity(100));
        s.show(&mut v);
        most = most.max(v.flakes.len());
        assert!(v.depth.iter().all(|d| (0.0..=DEEPEST as f32 + 1e-6).contains(d)));
    }
    println!("{most} flakes at most, {:.1} us a block", t.elapsed().as_secs_f64() * 1e6 / 20_000.0);
    assert!(most > 100 && most + 100 <= MAX_FLAKES);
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
        let s = Settings { mode: Mode::Snow, ..s };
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
    // C major, chromatic below.
    let s = Settings { scale: 0b1010_1011_0101, snow_channels: [2, 5], snow: Weather { plough: Plough::Every(16), ..windy() }, ..Settings::default() };
    let mut h = Host::new(s);
    h.run(48_000 * 20, 333, &[]);
    let mut there = Scenery::default();
    h.seq.snow().show(&mut there);
    h.playing = false;
    h.run(48_000 * 10, 512, &[]);
    let e = h.take();
    assert!(hanging(&e).is_empty());
    let ons: Vec<_> = e.iter().filter(|e| e.velocity > 0).collect();
    assert!(ons.len() > 60 && ons.iter().all(|e| 0b1010_1011_0101 & 1 << (e.key % 12) != 0));
    assert!(ons.iter().any(|e| e.channel == 2) && ons.iter().any(|e| e.channel == 5));
    assert!(ons.iter().all(|e| [2, 5].contains(&e.channel) && (s.vel_min..=s.vel_max).contains(&e.velocity)));
    assert!(ons.iter().map(|e| e.key).collect::<HashSet<_>>().len() > 5);
    // Once stopped, what was in the air is still heard as it lands, and nothing after it.
    let late = ons.iter().filter(|e| e.channel == 2 && e.frame >= 48_000 * 20).count();
    assert!(there.flakes.len() > 3 && late > 3 && late <= there.flakes.len(), "{late} of {}", there.flakes.len());
    assert!(h.seq.snow().still());
    h.run(48_000 * 4, 512, &[]);
    assert!(h.take().is_empty());
    // Or it is gone at once, but for what was let go by hand.
    h.s.tails = false;
    h.playing = true;
    h.run(48_000 * 4, 512, &[]);
    h.playing = false;
    h.take();
    h.run(512, 512, &[]);
    assert!(h.seq.snow().still() && h.take().iter().all(|e| e.velocity == 0));
    let s = h.s;
    h.seq.touch_snow(&s, Touch::Flake { x: 0.5, y: 0.5, size: 0.5 });
    h.run(48_000 * 4, 512, &[]);
    assert_eq!(h.take().iter().filter(|e| e.velocity > 0).count(), 1);
}

#[test]
fn by_hand_while_nothing_runs() {
    let mut h = Host::new(Settings { snow: Weather { seed: 9, ..Weather::default() }, ..Settings::default() });
    h.playing = false;
    h.run(48_000, 512, &[]);
    assert!(h.take().is_empty());
    let s = h.s;
    h.seq.touch_snow(&s, Touch::Flake { x: 0.5, y: 0.5, size: 0.0 });
    h.seq.touch_snow(&s, Touch::Flake { x: 0.52, y: 0.4, size: 1.0 });
    h.run(512, 512, &[]);
    // These two and no others.
    let mut v = Scenery::default();
    h.seq.snow().show(&mut v);
    assert_eq!(v.flakes.len(), 2);
    h.run(48_000 * 4, 512, &[]);
    let e = h.take();
    let ons: Vec<_> = e.iter().filter(|e| e.velocity > 0).collect();
    // The big one is the low one.
    assert!(ons.len() == 2 && ons[0].key > ons[1].key && hanging(&e).is_empty(), "{ons:?}");
    // It lies there until the plough comes and plays it once more.
    h.seq.touch_snow(&s, Touch::Plough);
    h.run(48_000 * 8, 512, &[]);
    let e = h.take();
    let again: Vec<_> = e.iter().filter(|e| e.velocity > 0).collect();
    assert!(!again.is_empty() && again.iter().all(|e| ons.iter().any(|o| o.key == e.key)), "{again:?}");
    assert!(h.seq.snow().still());
}

#[test]
fn a_key_makes_it_snow() {
    let mut h = Host::new(Settings { keyboard: true, retrigger: true, snow: windy(), ..Settings::default() });
    h.playing = false;
    h.run(48_000, 256, &[]);
    assert!(h.take().is_empty());
    let key = |frame, velocity| Input { frame, key: 65, velocity };
    h.run(96_000, 256, &[key(100, 90)]);
    let a = h.take();
    // What is in the air still lands.
    h.run(48_000 * 8, 256, &[key(100, 0)]);
    let late = h.take();
    assert!(late.iter().any(|e| e.velocity > 0) && hanging(&[a.clone(), late].concat()).is_empty());
    assert!(a.iter().all(|e| e.key >= 65) && a.iter().filter(|e| e.velocity > 0).count() > 5);
    // The same again with the next key.
    let from = h.frame;
    h.run(96_000, 256, &[key(100, 90)]);
    let first = |e: &[Event], from: usize| e.iter().filter(|e| e.velocity > 0).map(|e| (e.frame - from, e.key)).collect::<Vec<_>>();
    assert_eq!(first(&a, 48_000), first(&h.take(), from));
}
