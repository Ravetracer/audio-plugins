//! The Game of Life, by itself and through the sequencer.

use harpulse_engine::life::{Board, End, Hit, LEAST, Life, MAX_COLUMNS, MAX_ROWS, Rules, STAMPS, Show, WORLD, Way, stamp};
use harpulse_engine::seq::{Clock, Event, Input, Mode, Output, Sequencer, Settings};

fn dense(seed: u64) -> Board {
    Board::default().filled(80, seed, 16, 16)
}

fn go(l: &mut Life, r: &Rules, to: f64, step: f64) -> Vec<Hit> {
    let mut out = Vec::with_capacity(200_000);
    while l.time() < to {
        let t = (l.time() + step).min(to);
        l.run(r, t, &mut out);
    }
    out
}

fn play(b: &Board, r: &Rules, from: f64, to: f64, step: f64) -> Vec<Hit> {
    let mut l = Life::default();
    l.set_board(b, 1);
    l.seek(r, from, 7);
    go(&mut l, r, to, step)
}

fn same(a: &[Hit], b: &[Hit], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    for (x, y) in a.iter().zip(b) {
        assert!((x.t - y.t).abs() < 1e-9 && Hit { t: 0.0, ..*x } == Hit { t: 0.0, ..*y }, "{what}: {x:?} {y:?}");
    }
}

/// The board at the start of a generation.
fn at(b: &Board, r: &Rules, number: usize) -> Board {
    let mut l = Life::default();
    l.set_board(b, 1);
    let pass = if r.way == Way::Sweep { r.columns } else { 1 };
    l.seek(r, (number * pass) as f64 * r.step, 0);
    *l.cells()
}

/// By the book, one cell at a time.
fn slowly(b: &Board, rows: usize, columns: usize) -> Board {
    let mut to = Board::default();
    for r in 0..rows {
        for c in 0..columns {
            let near = (0..9).filter(|i| *i != 4);
            let n = near.filter(|i| b.has((r + rows + i / 3 - 1) % rows, (c + columns + i % 3 - 1) % columns)).count();
            to.set(r, c, n == 3 || n == 2 && b.has(r, c));
        }
    }
    to
}

#[test]
fn generations_go_by_the_book() {
    for (rows, columns) in [(8, 8), (16, 16), (9, 31), (32, 32), (11, 13), (32, 8)] {
        let r = Rules { rows, columns, end: End::Rest, ..Rules::default() };
        let mut b = Board::default().filled(rows * columns / 3, 5, rows, columns);
        for n in 0..60 {
            let next = slowly(&b, rows, columns);
            assert_eq!(at(&b, &r, 1), next, "{rows} x {columns}, generation {n}");
            b = next;
        }
    }
}

#[test]
fn a_glider_climbs_round_the_edges() {
    let r = Rules::default();
    let b = Board::default().stamped(&stamp(0, 0), 8, 8, 16, 16);
    assert_eq!(b.count(), 5);
    // Four generations take it a row down and a column on; sixteen times that, home.
    assert_eq!(at(&b, &r, 4), b.moved(-1, 1, 16, 16));
    assert_eq!(at(&b, &r, 64), b);
    assert_eq!(at(&b, &r, 40), b.moved(-10, 10, 16, 16));
}

#[test]
fn the_first_pass_is_the_painting() {
    let b = dense(3);
    let hits = play(&b, &Rules { most: 16, ..Rules::default() }, 0.0, 4.0, 0.013);
    let mut heard = Board::default();
    for h in &hits {
        assert_eq!((h.loud, h.longer), (1.0, 0.0));
        heard.set(h.row, (h.t / 0.25).round() as usize, true);
    }
    assert_eq!((hits.len(), heard), (80, b));
}

#[test]
fn block_sizes_change_nothing() {
    for way in [Way::Sweep, Way::Births] {
        for end in [End::Again, End::Sprinkle, End::Rest] {
            for step in [0.25, 1.0 / 6.0] {
                let r = Rules { way, end, step, join: true, ..Rules::default() };
                let a = play(&dense(4), &r, 0.0, 200.0, 0.25);
                assert!(a.len() > 100, "{}", a.len());
                for by in [0.0107, 0.333, 3.0] {
                    same(&a, &play(&dense(4), &r, 0.0, 200.0, by), &format!("{way:?} {end:?}, blocks of {by}"));
                }
            }
        }
    }
}

#[test]
fn every_place_in_the_song_plays_the_same() {
    for way in [Way::Sweep, Way::Births] {
        for (end, repeat) in [(End::Again, None), (End::Sprinkle, None), (End::Again, Some(8)), (End::Rest, Some(64))] {
            let r = Rules { way, end, repeat, step: 1.0 / 6.0, join: true, columns: 11, ..Rules::default() };
            let all = play(&dense(9), &r, 0.0, 420.0, 0.1);
            for from in [0.0, 5.0, 17.3, 66.0, 130.01, 300.0, 398.7] {
                let later: Vec<_> = all.iter().filter(|h| h.t >= from - 1e-6).copied().collect();
                same(&later, &play(&dense(9), &r, from, 420.0, 0.1), &format!("{way:?} {end:?} {repeat:?} from {from}"));
            }
        }
    }
}

#[test]
fn the_painting_comes_back() {
    let b = dense(2);
    for way in [Way::Sweep, Way::Births] {
        let r = Rules { way, repeat: Some(8), ..Rules::default() };
        assert!((1..8).all(|n| at(&b, &r, n) != b) && at(&b, &r, 8) == b && at(&b, &r, 80) == b);
        let long = Rules { way, end: End::Sprinkle, ..Rules::default() };
        assert!(at(&b, &long, WORLD as usize) == b && at(&b, &long, WORLD as usize + 3) == at(&b, &long, 3));
    }
}

#[test]
fn a_board_that_dies_or_stands_still_goes_on() {
    let r = |end| Rules { end, ..Rules::default() };
    // Two cells die at once.
    let mut two = Board::default();
    two.set(3, 3, true);
    two.set(3, 4, true);
    assert_eq!(at(&two, &r(End::Again), 1), two);
    assert!(at(&two, &r(End::Rest), 1).empty() && at(&two, &r(End::Rest), 50).empty());
    assert!(at(&two, &r(End::Sprinkle), 1).count() >= 4);
    assert!(at(&Board::default(), &r(End::Sprinkle), 1).count() >= 4 && at(&Board::default(), &r(End::Again), 9).empty());
    // A blinker goes on for ever, without a stumble when it starts again.
    let blinker = Board::default().stamped(&stamp(2, 0), 5, 5, 16, 16);
    for n in 0..20 {
        assert_eq!(at(&blinker, &r(End::Again), n) == blinker, n % 2 == 0, "generation {n}");
    }
    // Sprinkled on, nothing is the same for long.
    for seed in 0..10 {
        let (b, r) = (dense(seed), r(End::Sprinkle));
        let mut same = 0;
        for n in 0..600 {
            same = if at(&b, &r, n) == at(&b, &r, n + 2) { same + 1 } else { 0 };
            assert!(same < 4, "seed {seed}: the same from generation {n}");
        }
    }
}

#[test]
fn hold_keeps_the_painting() {
    let b = dense(6);
    let r = Rules { hold: true, ..Rules::default() };
    let all = play(&b, &r, 0.0, 16.0, 0.1);
    let bar = |n: f64| -> Vec<_> {
        let of = all.iter().filter(|h| (n * 4.0 - 1e-6..n * 4.0 + 4.0 - 1e-6).contains(&h.t));
        of.map(|h| ((h.t * 4.0).round() as i64 % 16, h.row, h.loud.to_bits())).collect()
    };
    // More than eight at once are not the same ones every time; here there are none.
    assert!(!bar(0.0).is_empty() && (1..4).all(|n| bar(f64::from(n)) == bar(0.0)));
    assert!(play(&b, &Rules { way: Way::Births, ..r }, 0.0, 16.0, 0.1).is_empty());
    // Let go, it lives on from there.
    let mut l = Life::default();
    l.set_board(&b, 1);
    l.seek(&r, 0.0, 0);
    let _ = go(&mut l, &r, 9.0, 0.1);
    assert_eq!(*l.cells(), b);
    let _ = go(&mut l, &Rules { hold: false, ..r }, 13.0, 0.1);
    assert_eq!(*l.cells(), at(&b, &Rules::default(), 1));
}

#[test]
fn painting_goes_on_from_what_is_there() {
    let r = Rules::default();
    let mut l = Life::default();
    l.set_board(&dense(1), 1);
    l.seek(&r, 0.0, 0);
    let _ = go(&mut l, &r, 21.0, 0.1);
    let mut s = Show::default();
    l.show(&mut s);
    assert!(s.running && s.number == 5 && s.cells == at(&dense(1), &r, 5) && s.serial == 1);
    let old = (0..16).flat_map(|r| (0..16).map(move |c| (r, c))).find(|c| s.age(c.0, c.1) > 1).unwrap();
    let mut b = s.cells;
    let free = (0..16).find(|c| !b.has(0, *c)).unwrap();
    b.set(0, free, true);
    l.set_board(&b, 2);
    let mut now = Show::default();
    l.show(&mut now);
    assert!(now.cells == b && now.serial == 2 && now.age(old.0, old.1) == s.age(old.0, old.1) && now.age(0, free) == 0);
    let _ = go(&mut l, &r, 25.0, 0.1);
    assert_eq!(*l.cells(), at(&b, &r, 1));
    // Stopped, the painting is back, and what was there last can still be had.
    l.rest();
    l.show(&mut s);
    assert!(!s.running && s.cells == b && s.last == at(&b, &r, 1));
}

#[test]
fn no_more_notes_than_wanted() {
    for way in [Way::Sweep, Way::Births] {
        for most in [1, 3, 8] {
            let hits = play(&dense(8), &Rules { way, most, ..Rules::default() }, 0.0, 100.0, 0.1);
            let at_once = |h: &Hit| hits.iter().filter(|o| (o.t - h.t).abs() < 1e-6).count();
            assert_eq!(hits.iter().map(at_once).max(), Some(most), "{way:?}");
            assert!(hits.windows(2).all(|w| w[1].t > w[0].t + 1e-6 || w[1].row > w[0].row));
        }
    }
}

#[test]
fn old_cells_are_softer() {
    // A block: it stands still, so nothing else changes.
    let b = Board::read(["##", "##", "..", ".."].into_iter());
    let r = Rules { end: End::Rest, fade: 1.0, ..Rules::default() };
    let hits = play(&b, &r, 0.0, 200.0, 0.1);
    let loud: Vec<_> = hits.iter().step_by(4).map(|h| h.loud).collect();
    assert!(loud[0] == 1.0 && loud.windows(2).all(|w| w[1] <= w[0]) && loud[40] < 0.02, "{loud:?}");
    assert!(play(&b, &Rules { fade: 0.0, ..r }, 0.0, 200.0, 0.1).iter().all(|h| h.loud == 1.0));
}

#[test]
fn neighbours_join() {
    let b = Board::read(["#..###..#......#"].into_iter());
    let r = Rules { join: true, ..Rules::default() };
    let hits = play(&b, &r, 0.0, 4.0 - 1e-3, 0.1);
    let v: Vec<_> = hits.iter().map(|h| ((h.t * 4.0).round() as i32, h.longer)).collect();
    assert_eq!(v, [(0, 0.0), (3, 0.5), (8, 0.0), (15, 0.0)]);
    // Births: the blinker's two new cells last a generation, a block's fourth cell lasts.
    let births = Rules { way: Way::Births, end: End::Rest, ..r };
    let corner = Board::read(["##", "#.", "..", ".."].into_iter());
    let hits = play(&corner, &births, 0.0, 10.0, 0.1);
    assert_eq!(hits.iter().map(|h| h.row).collect::<Vec<_>>(), [2, 3, 2]);
    assert!(hits.iter().all(|h| h.longer > 7.0));
    let blinker = play(&Board::read(["###", "...", "..."].into_iter()), &births, 0.0, 2.0, 0.1);
    assert!(blinker.len() > 10 && blinker[1..].iter().all(|h| h.longer == 0.0));
}

#[test]
fn boards_are_painted() {
    let b = dense(1);
    for count in [0, 10, 80, 200, 256] {
        let f = b.filled(count, 5, 16, 16);
        assert_eq!(f.cut(16, 16).count(), count);
        // And back, when it only ever grew.
        assert!(count < 80 || f.filled(80, 5, 16, 16).count() == 80);
    }
    // What lies outside a small board stays there.
    let mut wide = Board::default();
    wide.set(20, 30, true);
    assert!(wide.filled(9, 1, 8, 8).has(20, 30) && wide.moved(3, -2, 8, 8).has(20, 30));
    assert!(wide.with(&dense(1), 16, 16).has(20, 30) && wide.cut(16, 16).empty());
    assert_eq!(b.moved(5, -3, 16, 16).moved(-5, 3, 16, 16), b);
    for i in 0..STAMPS.len() {
        for turns in 0..4 {
            let s = stamp(i, turns);
            let on = Board::default().stamped(&s, 0, 31, MAX_ROWS, MAX_COLUMNS);
            assert_eq!((on.count(), s.len()), (s.len(), stamp(i, 0).len()), "{}", STAMPS[i].0);
        }
        assert!(STAMPS[i].1.iter().all(|l| l.len() == STAMPS[i].1[0].len()));
    }
}

#[test]
fn a_jump_is_quick() {
    // The furthest there is, on the largest board.
    let b = Board::default().filled(300, 1, 32, 32);
    let r = Rules { way: Way::Births, end: End::Sprinkle, rows: 32, columns: 32, step: 0.125, ..Rules::default() };
    let mut l = Life::default();
    l.set_board(&b, 1);
    // The fastest of some tries: others share the machine.
    let one = (0..20)
        .map(|n| {
            let t = std::time::Instant::now();
            l.seek(&r, (WORLD - 1 - n) as f64 * 0.125, 0);
            t.elapsed().as_secs_f64() * 1e3
        })
        .fold(f64::INFINITY, f64::min);
    println!("a jump over {WORLD} generations: {one:.2} ms");
    assert!(cfg!(debug_assertions) || one < 5.0, "{one} ms");
}

// ---- through the sequencer -------------------------------------------------

fn settings() -> Settings {
    Settings { mode: Mode::Life, ..Settings::default() }
}

fn run(s: &Settings, b: &Board, blocks: usize, playing: impl Fn(usize) -> bool, input: impl Fn(usize) -> Vec<Input>) -> Vec<(usize, Event)> {
    let mut q = Sequencer::default();
    q.set_board(b, 1);
    let (mut all, mut out, mut beat) = (Vec::new(), Output::default(), 0.0);
    for n in 0..blocks {
        out.clear();
        let clock = Clock { sample_rate: 48_000.0, tempo: Some(120.0), playing: playing(n), position: Some(beat) };
        q.process(s, &clock, 480, &input(n), &mut out);
        if playing(n) {
            beat += 480.0 / 24_000.0;
        }
        all.extend(out.events.iter().map(|e| (n * 480 + e.frame, *e)));
    }
    all
}

fn hanging(all: &[(usize, Event)]) -> usize {
    let mut on = std::collections::HashSet::new();
    for (_, e) in all {
        if e.velocity > 0 { on.insert((e.channel, e.key)); } else { on.remove(&(e.channel, e.key)); }
    }
    on.len()
}

#[test]
fn rows_are_notes_in_the_key() {
    // A cell in every row, a step apart.
    let mut b = Board::default();
    (0..32).for_each(|i| b.set(i, i, true));
    let chromatic = harpulse_engine::tables::COLLECTIONS.iter().position(|c| c.name == "Chromatic").unwrap();
    let life = Rules { rows: 32, columns: 32, hold: true, ..Rules::default() };
    // The highest note has no say.
    let s = Settings { life, life_channel: 4, collection: chromatic, scale: 0b1010_1011_0101, note_min: 48, note_max: 50, ..settings() };
    let all = run(&s, &b, 398, |_| true, |_| Vec::new());
    let on: Vec<_> = all.iter().filter(|e| e.1.velocity > 0).collect();
    let major: Vec<u8> = (48..128).filter(|k| [0, 2, 4, 5, 7, 9, 11].contains(&(k % 12))).take(32).collect();
    assert_eq!(on.iter().map(|e| e.1.key).collect::<Vec<_>>(), major);
    assert!(on.iter().enumerate().all(|(n, e)| e.0.abs_diff(n * 6000) <= 1 && e.1.channel == 4));
    // From high up there are not enough keys: the last octave again.
    let q = run(&Settings { note_min: 108, ..s }, &b, 398, |_| true, |_| Vec::new());
    let keys: Vec<_> = q.iter().filter(|e| e.1.velocity > 0).map(|e| e.1.key).collect();
    assert_eq!(keys.len(), 32);
    assert!(keys.iter().all(|k| (108..128).contains(k) && major.contains(&(k - 12 * ((k - 48) / 12)))), "{keys:?}");
}

#[test]
fn nothing_hangs_and_a_stop_is_a_stop() {
    for way in [Way::Sweep, Way::Births] {
        let s = Settings { life: Rules { way, join: true, ..Rules::default() }, ..settings() };
        let all = run(&s, &dense(3), 1500, |n| n < 1200 && !(500..600).contains(&n), |_| Vec::new());
        assert!(all.len() > 300 && hanging(&all) == 0, "{} {}", all.len(), hanging(&all));
        assert!(all.iter().all(|e| e.0 <= 1200 * 480 && (e.1.velocity == 0 || !(500 * 480..600 * 480).contains(&e.0))));
    }
}

#[test]
fn a_key_starts_it_from_that_key_up() {
    let s = Settings { keyboard: true, retrigger: true, ..settings() };
    let key = |n| match n {
        100 => vec![Input { frame: 10, key: 65, velocity: 90 }],
        500 => vec![Input { frame: 0, key: 65, velocity: 0 }],
        _ => Vec::new(),
    };
    let b = Board::read(["#..#", ".#..", "#..."].into_iter());
    let all = run(&s, &b, 800, |_| false, key);
    let on: Vec<_> = all.iter().filter(|e| e.1.velocity > 0).collect();
    assert_eq!((on[0].0, on[0].1.key), (48_010, 65));
    assert!(on.iter().all(|e| e.0 < 240_000 && e.1.key >= 65 && e.1.velocity <= 90) && hanging(&all) == 0);
}

#[test]
fn sizes_are_put_right() {
    let r = Rules { rows: 0, columns: 99, step: 0.0, most: 0, ..Rules::default() };
    let mut l = Life::default();
    l.set_board(&dense(1), 1);
    l.seek(&r, 0.0, 0);
    let mut out = Vec::with_capacity(100);
    l.run(&r, 0.05, &mut out);
    assert!(out.len() <= 100 && out.iter().all(|h| h.row < LEAST));
}
