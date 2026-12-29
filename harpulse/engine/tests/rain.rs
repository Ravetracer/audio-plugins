//! The rain through the sequencer: what a host gets.

use harpulse_engine::rain::{Answer, Layout, Line, Resonance, Sound, Tap, Weather};
use harpulse_engine::seq::{Clock, Event, FIRST_TAP, Input, Mode, Output, Sequencer, Settings};

const RATE: f64 = 48_000.0;

struct Host {
    seq: Sequencer,
    s: Settings,
    tempo: f64,
    playing: bool,
    beat: f64,
    frame: usize,
    got: Vec<Event>,
}

impl Host {
    fn new(l: &Layout, s: Settings) -> Self {
        let mut seq = Sequencer::default();
        seq.set_layout(l);
        Self {
            seq,
            s: Settings { mode: Mode::Rain, ..s },
            tempo: 120.0,
            playing: true,
            beat: 0.0,
            frame: 0,
            got: Vec::new(),
        }
    }

    fn run(&mut self, frames: usize, block: usize, input: &[Input]) -> &mut Self {
        let mut out = Output::default();
        let mut done = 0;
        while done < frames {
            let n = block.min(frames - done);
            out.clear();
            let clock =
                Clock { sample_rate: RATE, tempo: Some(self.tempo), playing: self.playing, position: Some(self.beat) };
            let evs: Vec<Input> = input
                .iter()
                .filter(|e| (done..done + n).contains(&e.frame))
                .map(|e| Input { frame: e.frame - done, ..*e })
                .collect();
            self.seq.process(&self.s, &clock, n, &evs, &mut out);
            assert!(out.events.iter().all(|e| e.frame < n), "event outside its block");
            out.events.sort_by_key(|e| e.frame);
            self.got.extend(out.events.iter().map(|e| Event { frame: e.frame + self.frame, ..*e }));
            self.frame += n;
            done += n;
            if self.playing {
                self.beat += n as f64 / RATE * self.tempo / 60.0;
            }
        }
        self
    }

    fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.got)
    }
}

fn paired(ev: &[Event], closed: bool) {
    let mut open = std::collections::HashSet::new();
    for e in ev {
        if e.velocity > 0 {
            assert!(open.insert((e.channel, e.key)), "double on {e:?}");
        } else {
            assert!(open.remove(&(e.channel, e.key)), "stray off {e:?}");
        }
    }
    assert!(!closed || open.is_empty(), "hanging: {open:?}");
}

fn layout() -> Layout {
    let line = |x, y, length, angle| Line { x, y, length, angle, ..Line::default() };
    let mut l = Layout::new(
        &[
            Tap { x: 0.3, drops: 2, ..Tap::default() },
            Tap { x: 0.62, drops: 3, beats: 2, channel: 5, ..Tap::default() },
        ],
        &[
            line(0.3, 0.25, 0.2, 15.0),
            line(0.5, 0.4, 0.12, -20.0),
            line(0.62, 0.3, 0.09, 10.0),
            line(0.75, 0.55, 0.3, -8.0),
            line(0.35, 0.65, 0.24, 5.0),
        ],
    );
    l.lines[2].channel = 3;
    l
}

fn windy() -> Settings {
    Settings {
        weather: Weather { wind: 0.5, ..Weather::default() },
        probability: 0.8,
        random_velocity: true,
        ..Settings::default()
    }
}

fn ons(ev: &[Event]) -> Vec<Event> {
    ev.iter().filter(|e| e.velocity > 0).copied().collect()
}

#[test]
fn block_sizes_and_tempo_change_nothing_in_the_pattern() {
    let a = Host::new(&layout(), windy()).run(RATE as usize * 16, 256, &[]).take();
    assert!(ons(&a).len() > 60, "{}", ons(&a).len());
    paired(&a, false);
    for block in [32, 777, 4096] {
        let b = Host::new(&layout(), windy()).run(RATE as usize * 16, block, &[]).take();
        assert_eq!(a.len(), b.len(), "blocks of {block}");
        for (x, y) in a.iter().zip(&b) {
            assert!(
                x.frame.abs_diff(y.frame) <= 1 && (x.key, x.velocity, x.channel) == (y.key, y.velocity, y.channel),
                "{x:?} {y:?}"
            );
        }
    }
    let mut slow = Host::new(&layout(), windy());
    slow.tempo = 60.0;
    let b = ons(&slow.run(RATE as usize * 32, 256, &[]).take());
    let a = ons(&a);
    assert_eq!(a.len(), b.len());
    assert!(
        a.iter()
            .zip(&b)
            .all(|(x, y)| (2 * x.frame).abs_diff(y.frame) <= 2 && x.key == y.key && x.velocity == y.velocity)
    );
}

#[test]
fn a_place_in_the_song_always_plays_the_same() {
    let whole = ons(&Host::new(&layout(), windy()).run(RATE as usize * 16, 256, &[]).take());
    let mut h = Host::new(&layout(), windy());
    h.run(100_000, 512, &[]).take();
    for beat in [16.0, 9.5, 16.0] {
        h.beat = beat;
        let from = h.frame;
        let part = ons(&h.run(96_000, 512, &[]).take());
        let there = (beat * RATE / 2.0) as usize;
        let same: Vec<_> = whole.iter().filter(|e| (there..there + 96_000).contains(&e.frame)).collect();
        assert_eq!(part.len(), same.len(), "at beat {beat}");
        for (a, b) in part.iter().zip(same) {
            assert!((a.frame - from).abs_diff(b.frame - there) <= 1 && a.key == b.key && a.velocity == b.velocity);
        }
    }
    h.playing = false;
    // What is in the air falls on; then it is quiet.
    h.run(33 * 24_000, 512, &[]).take();
    assert!(ons(&h.run(96_000, 512, &[]).take()).is_empty());
    h.s.weather.fresh = true;
    let mut pass = || {
        h.playing = true;
        h.beat = 16.0;
        let e: Vec<_> = ons(&h.run(96_000, 512, &[]).take()).iter().map(|e| (e.key, e.velocity)).collect();
        h.playing = false;
        h.run(4800, 512, &[]).take();
        e
    };
    assert_ne!(pass(), pass());
}

#[test]
fn channels_and_keys() {
    let ev = ons(&Host::new(&layout(), Settings::default()).run(RATE as usize * 8, 256, &[]).take());
    let mut channels: Vec<u8> = ev.iter().map(|e| e.channel).collect();
    channels.sort_unstable();
    channels.dedup();
    // The second tap's own, and the strings' for the first.
    assert_eq!(channels, [0, 4]);
    let mut l = layout();
    l.lines[0].key = Some(99);
    let mut h = Host::new(&l, Settings::default());
    let ev = ons(&h.run(RATE as usize * 8, 256, &[]).take());
    assert!(ev.iter().any(|e| e.key == 99) && ev.iter().any(|e| e.key < 90));
    // Louder from further up.
    assert!(ev.iter().map(|e| e.velocity).max() > ev.iter().map(|e| e.velocity).min());
    h.s.scale = 0;
    let ev = ons(&h.run(RATE as usize * 8, 256, &[]).take());
    assert!(!ev.is_empty() && ev.iter().all(|e| e.key == 99));
}

#[test]
fn what_is_in_the_air_is_heard_after_a_stop() {
    let mut h = Host::new(&layout(), Settings::default());
    h.run(100_000, 256, &[]);
    h.playing = false;
    // The last ones may be rolling for long.
    h.run(34 * 24_000, 256, &[]);
    let ev = h.take();
    paired(&ev, true);
    assert!(ons(&ev).iter().filter(|e| e.frame >= 100_000).count() > 2);
    assert!(h.seq.rain().dry());
    assert!(h.run(48_000, 256, &[]).take().is_empty());
    // Or it is gone at once, but for what was let go by hand.
    h.s.tails = false;
    h.playing = true;
    h.run(100_000, 256, &[]);
    h.playing = false;
    h.take();
    let ev = h.run(256, 256, &[]).take();
    assert!(ons(&ev).is_empty() && h.seq.rain().dry());
    h.seq.pluck(1 << FIRST_TAP);
    h.run(200_000, 256, &[]);
    let ev = h.take();
    paired(&ev, true);
    assert!(!ons(&ev).is_empty());
    // A string plucked, and one that is not there.
    h.seq.pluck(1 << 3 | 1 << 40);
    assert_eq!(ons(&h.run(48_000, 256, &[]).take()).len(), 1);
    assert_eq!(h.seq.rate(), 0.0);
}

#[test]
fn it_plays_from_a_key() {
    let s = Settings { keyboard: true, retrigger: true, vel_min: 1, vel_max: 127, ..Settings::default() };
    let mut h = Host::new(&layout(), s);
    let key = |frame, key, velocity| Input { frame, key, velocity };
    assert!(h.run(48_000, 256, &[]).take().is_empty());
    // While the key is down; what is in the air then falls on until the next.
    let down = |e: Vec<Event>, from: usize, to: usize| e.into_iter().filter(|e| (from..to).contains(&e.frame)).collect::<Vec<_>>();
    let a = down(ons(&h.run(96_000, 256, &[key(500, 48, 100), key(95_000, 48, 0)]).take()), 48_500, 142_500);
    let b = down(ons(&h.run(96_000, 256, &[key(700, 60, 100), key(95_000, 60, 0)]).take()), 144_700, 238_700);
    assert!(!a.is_empty() && a.iter().all(|e| e.key >= 48));
    // From the start with every key, twelve higher.
    assert_eq!(a.len(), b.len());
    assert!(a.iter().zip(&b).all(|(a, b)| (a.frame + 96_200).abs_diff(b.frame) <= 1 && a.key + 12 == b.key));
}

#[test]
fn changing_everything_while_it_rains() {
    let mut l = layout();
    let mut h = Host::new(&l, Settings::default());
    for n in 0..400u32 {
        let k = (n % 5) as usize;
        l.lines[k].angle = f64::from(n * 7 % 180);
        l.lines[k].sound = [Sound::On, Sound::Silent, Sound::Open][n as usize % 3];
        if n % 50 == 49 {
            l.remove_line(0);
            l.add_line(Line::default());
        }
        h.seq.set_layout(&l);
        h.s.mode = if n % 40 < 30 { Mode::Rain } else { Mode::Rings };
        h.s.weather.tilt = f64::from(n % 90) - 45.0;
        h.s.weather.gravity = f64::from(n % 7) * 0.5;
        h.run(3000, 256, &[]);
    }
    h.playing = false;
    h.run(200_000, 256, &[]);
    let ev = h.take();
    paired(&ev, true);
    assert!(ons(&ev).len() > 60, "{}", ons(&ev).len());
}

#[test]
fn a_plucked_string_is_answered_while_stopped() {
    let l = Layout::new(
        &[],
        &[
            Line { x: 0.4, y: 0.4, length: 0.2, angle: 30.0, key: Some(40), ..Line::default() },
            Line { x: 0.4, y: 0.4, length: 0.2, angle: -30.0, key: Some(50), sound: Sound::Open, channel: 3, ..Line::default() },
            Line { x: 0.8, y: 0.4, length: 0.2, key: Some(60), ..Line::default() },
        ],
    );
    let resonance = Resonance { answer: Answer::Later, time: 0.5, strength: 0.5 };
    let s = Settings { weather: Weather { resonance, ..Weather::default() }, ..Settings::default() };
    for block in [64, 1000] {
        let mut h = Host::new(&l, Settings { link: true, ..s });
        h.playing = false;
        h.run(4800, block, &[]);
        h.seq.pluck(1);
        h.run(96_000, block, &[]);
        let ev = h.take();
        paired(&ev, true);
        let on = ons(&ev);
        assert_eq!(on.iter().map(|e| (e.channel, e.key)).collect::<Vec<_>>(), [(0, 40), (2, 50)]);
        // Half a beat at 120.
        assert!((on[1].frame - on[0].frame).abs_diff(12_000) <= 1, "{on:?}");
        assert!(on[1].velocity < on[0].velocity, "{on:?}");
    }
}
