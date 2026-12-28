//! The sequencer against timings worked out by hand.

use harpulse_engine::seq::{Clock, Event, Input, Length, Output, Sequencer, Settings};

const RATE: f64 = 48_000.0;
/// Frames in a quarter note at 120 BPM.
const BEAT: usize = 24_000;

/// A host playing from `start` beats at 120 BPM.
fn play(s: &Settings, start: f64, frames: usize, block: usize, input: &[Input]) -> Vec<Event> {
    let mut seq = Sequencer::default();
    run(&mut seq, s, start, frames, block, input, true)
}

fn run(seq: &mut Sequencer, s: &Settings, start: f64, frames: usize, block: usize, input: &[Input], playing: bool) -> Vec<Event> {
    let mut all = Vec::new();
    let mut out = Output::default();
    let mut pos = 0;
    while pos < frames {
        let n = block.min(frames - pos);
        out.clear();
        let clock = Clock {
            sample_rate: RATE,
            tempo: Some(120.0),
            playing,
            position: Some(start + if playing { pos as f64 / BEAT as f64 } else { 0.0 }),
        };
        let evs: Vec<Input> = input
            .iter()
            .filter(|e| (pos..pos + n).contains(&e.frame))
            .map(|e| Input { frame: e.frame - pos, ..*e })
            .collect();
        seq.process(s, &clock, n, &evs, &mut out);
        assert!(out.events.iter().all(|e| e.frame < n), "event outside its block");
        let mut evs = out.events.clone();
        evs.sort_by_key(|e| e.frame);
        all.extend(evs.iter().map(|e| Event { frame: e.frame + pos, ..*e }));
        pos += n;
    }
    all
}

fn ons(ev: &[Event]) -> Vec<(usize, u8)> {
    ev.iter().filter(|e| e.velocity > 0).map(|e| (e.frame, e.key)).collect()
}

/// Every on is followed by its off, and no key is started twice.
fn assert_paired(ev: &[Event], all_closed: bool) {
    let mut open = std::collections::HashSet::new();
    for e in ev {
        if e.velocity > 0 {
            assert!(open.insert((e.channel, e.key)), "double on {e:?}");
        } else {
            assert!(open.remove(&(e.channel, e.key)), "stray off {e:?}");
        }
    }
    assert!(!all_closed || open.is_empty(), "hanging notes: {open:?}");
}

#[test]
fn sixteenths() {
    // 16 notes, 1/16 of a turn apart, one bar, a loop of 4 beats: straight
    // sixteenth notes, upwards, over and over.
    let s = Settings::default();
    let ev = play(&s, 0.0, 8 * BEAT, 256, &[]);
    let on = ons(&ev);
    assert_eq!(on.len(), 32);
    for (i, (f, _)) in on.iter().enumerate() {
        assert_eq!(*f, i * BEAT / 4);
    }
    assert_eq!(on[..5].iter().map(|o| o.1).collect::<Vec<_>>(), [60, 63, 65, 67, 70]);
    assert_eq!(on[0].1, on[16].1);
    assert_paired(&ev, false);
}

#[test]
fn length_in_seconds_and_in_loops() {
    let mut s = Settings { count: 1, length: Length::Seconds(0.1), ..Settings::default() };
    let ev = play(&s, 0.0, 4 * BEAT, 100, &[]);
    assert_eq!((ev[0].frame, ev[1].frame, ev[1].velocity), (0, 4800, 0));
    s.length = Length::Loop(0.5);
    let ev = play(&s, 0.0, 4 * BEAT, 100, &[]);
    assert_eq!(ev[1].frame, 2 * BEAT);
}

#[test]
fn block_size_changes_nothing() {
    let mut s = Settings { count: 37, step: 4, free: 0.266, even: 0.406, speed: 0.31, ..Settings::default() };
    for b in [1, 3, 4, 7] {
        s.bars[b].active = true;
    }
    let a = play(&s, 0.0, 40 * BEAT, 512, &[]);
    assert!(a.len() > 1000);
    assert_paired(&a, false);
    for block in [1, 37, 64, 1021, 8192] {
        let b = play(&s, 0.0, 40 * BEAT, block, &[]);
        let (x, y) = (ons(&a), ons(&b));
        assert_eq!(x.len(), y.len(), "block {block}");
        for (p, q) in x.iter().zip(&y) {
            assert!(p.0.abs_diff(q.0) <= 1, "block {block}: {p:?} {q:?}");
        }
    }
}

#[test]
fn every_bar_plays_every_note_once_a_loop() {
    for invert in [false, true] {
        for speed in [0.0, 1.0, -1.0] {
            let mut s = Settings { count: 12, step: 7, free: 0.031, invert, speed, probability: 1.0, ..Settings::default() };
            for b in &mut s.bars {
                b.active = true;
            }
            // Channels keep the bars apart, or equal keys would merge.
            for (i, b) in s.bars.iter_mut().enumerate() {
                b.channel = i as u8;
            }
            s.length = Length::Seconds(0.0001);
            // With a speed offset the pattern closes after `count` loops, in
            // which note i makes 12 + speed * i turns.
            let ev = play(&s, 0.0, 12 * 4 * BEAT, 333, &[]);
            let turns: f64 = (0..12).map(|i| 12.0 + speed * f64::from(i)).sum();
            assert_eq!(ons(&ev).len(), turns as usize * harpulse_engine::BARS, "invert {invert}, speed {speed}");
        }
    }
}

#[test]
fn invert_reverses_the_order() {
    let mut s = Settings { count: 4, step: 4, ..Settings::default() };
    let up = ons(&play(&s, 0.0, 4 * BEAT, 128, &[]));
    assert_eq!(up.iter().map(|o| o.1).collect::<Vec<_>>(), [60, 63, 65, 67]);
    s.invert = true;
    let down = ons(&play(&s, 0.0, 4 * BEAT, 128, &[]));
    assert_eq!(down.iter().map(|o| o.1).collect::<Vec<_>>(), [60, 67, 65, 63]);
}

#[test]
fn follows_the_song_position() {
    let s = Settings::default();
    // From the middle of a loop: what plays is what would have played there.
    let whole = ons(&play(&s, 0.0, 8 * BEAT, 256, &[]));
    let late = ons(&play(&s, 2.5, 4 * BEAT, 256, &[]));
    let part: Vec<_> = whole.iter().filter(|o| (5 * BEAT / 2..13 * BEAT / 2).contains(&o.0)).map(|o| (o.0 - 5 * BEAT / 2, o.1)).collect();
    assert_eq!(late, part);

    // A jump back to the loop start plays its first note again.
    let mut seq = Sequencer::default();
    run(&mut seq, &s, 0.0, 4 * BEAT, 256, &[], true);
    let again = ons(&run(&mut seq, &s, 0.0, BEAT, 256, &[], true));
    assert_eq!(again[0], (0, 60));
}

#[test]
fn retrigger_starts_at_the_first_note() {
    let s = Settings { retrigger: true, ..Settings::default() };
    let mut seq = Sequencer::default();
    let a = ons(&run(&mut seq, &s, 1.37, BEAT, 256, &[], true));
    assert_eq!(a[0], (0, 60));
    // Stopped and started again.
    let off = run(&mut seq, &s, 1.37, 256, 256, &[], false);
    assert!(off.iter().all(|e| e.velocity == 0));
    let b = ons(&run(&mut seq, &s, 9.1, BEAT, 256, &[], true));
    assert_eq!(a, b);
}

#[test]
fn own_play_button_pauses_and_goes_on() {
    let mut s = Settings { link: false, play: true, ..Settings::default() };
    let mut seq = Sequencer::default();
    let a = ons(&run(&mut seq, &s, 0.0, BEAT, 256, &[], false));
    assert_eq!(a.len(), 4);
    s.play = false;
    let ev = run(&mut seq, &s, 0.0, 512, 256, &[], false);
    assert!(ons(&ev).is_empty());
    s.play = true;
    let b = ons(&run(&mut seq, &s, 0.0, BEAT, 256, &[], false));
    assert_eq!(b.iter().map(|o| o.1).collect::<Vec<_>>(), [70, 72, 75, 77]);
}

#[test]
fn stopping_ends_every_note() {
    let mut s = Settings { length: Length::Seconds(10.0), ..Settings::default() };
    let mut seq = Sequencer::default();
    let mut ev = run(&mut seq, &s, 0.0, 6 * BEAT, 256, &[], true);
    ev.extend(run(&mut seq, &s, 0.0, 256, 256, &[], false));
    assert_paired(&ev, true);
    let mut ev = run(&mut seq, &s, 0.0, BEAT, 256, &[], true);
    s.bypass = true;
    ev.extend(run(&mut seq, &s, 1.0, 256, 256, &[], true));
    assert_paired(&ev, true);
}

#[test]
fn keyboard_mode() {
    let s = Settings { keyboard: true, retrigger: true, vel_min: 20, vel_max: 90, ..Settings::default() };
    let input = [
        Input { frame: 1000, key: 48, velocity: 127 },
        Input { frame: 1000 + BEAT, key: 50, velocity: 64 },
        Input { frame: 1000 + 2 * BEAT, key: 50, velocity: 0 },
        Input { frame: 1000 + 3 * BEAT, key: 48, velocity: 0 },
    ];
    let ev = play(&s, 0.0, 5 * BEAT, 512, &input);
    assert_paired(&ev, true);
    let on: Vec<_> = ev.iter().filter(|e| e.velocity > 0).collect();
    assert_eq!((on[0].frame, on[0].key, on[0].velocity), (1000, 48, 90));
    let second = on.iter().find(|e| e.frame >= 1000 + BEAT).unwrap();
    assert_eq!((second.frame, second.key, second.velocity), (1000 + BEAT, 50, 64));
    // The first key is still held when the second is let go.
    let back = on.iter().find(|e| e.frame >= 1000 + 2 * BEAT).unwrap();
    assert_eq!((back.key as i32 - 48) % 12 % 12, [0, 3, 5, 7, 10].into_iter().find(|d| *d == (back.key as i32 - 48) % 12).unwrap());
    assert!(on.iter().all(|e| e.frame < 1000 + 3 * BEAT));
}

#[test]
fn input_notes_are_the_collection_and_stay() {
    let s = Settings { use_input: true, count: 3, step: 3, note_min: 48, note_max: 72, ..Settings::default() };
    let input = [
        Input { frame: 0, key: 50, velocity: 100 },
        Input { frame: 0, key: 53, velocity: 100 },
        Input { frame: 0, key: 57, velocity: 100 },
        Input { frame: 900, key: 50, velocity: 0 },
        Input { frame: 900, key: 53, velocity: 0 },
        Input { frame: 900, key: 57, velocity: 0 },
    ];
    let on = ons(&play(&s, 0.0, 8 * BEAT, 512, &input));
    assert_eq!(on.iter().map(|o| o.1).collect::<Vec<_>>(), [50, 53, 57, 50, 53, 57]);
}

#[test]
fn disabled_notes_and_probability() {
    let mut s = Settings { enabled: !0b10, ..Settings::default() };
    assert_eq!(ons(&play(&s, 0.0, 4 * BEAT, 256, &[])).len(), 15);
    s.enabled = u128::MAX;
    s.probability = 0.0;
    assert!(play(&s, 0.0, 4 * BEAT, 256, &[]).is_empty());
    s.probability = 0.5;
    let n = ons(&play(&s, 0.0, 400 * BEAT, 4096, &[])).len();
    assert!((700..900).contains(&n), "{n} of 1600");
}

#[test]
fn bars_have_channels_and_octaves() {
    let mut s = Settings { count: 1, note_min: 60, ..Settings::default() };
    s.bars[2].active = true;
    s.bars[2].channel = 5;
    s.bars[2].octave = 12;
    s.bars[4] = harpulse_engine::seq::Bar { active: true, channel: 9, octave: 0, random: true, pool: 0b100_0001 };
    let ev = play(&s, 0.0, 400 * BEAT, 512, &[]);
    let on: Vec<_> = ev.iter().filter(|e| e.velocity > 0).collect();
    assert_eq!((on[0].frame, on[0].channel, on[0].key), (0, 0, 60));
    assert_eq!((on[1].frame, on[1].channel, on[1].key), (BEAT, 5, 72));
    let r: Vec<_> = on.iter().filter(|e| e.channel == 9).map(|e| e.key).collect();
    assert_eq!(r.len(), 100);
    assert!(r.contains(&24) && r.contains(&96) && r.iter().all(|k| *k == 24 || *k == 96));
}

#[test]
fn the_other_eight_bars_stand_in_between() {
    // One note, one turn in four beats: a sixteenth of a turn is a quarter beat.
    let mut s = Settings { count: 1, ..Settings::default() };
    for (b, place) in [(8, 1), (9, 3), (15, 15), (7, 14), (1, 2)] {
        assert_eq!((harpulse_engine::bar_place(b), harpulse_engine::bar_at(place)), (place, b));
        s.bars.iter_mut().for_each(|x| x.active = false);
        s.bars[b].active = true;
        let on = ons(&play(&s, 0.0, 4 * BEAT, 512, &[]));
        assert_eq!(on.iter().map(|e| e.0).collect::<Vec<_>>(), [place * BEAT / 4], "bar {b}");
    }
    s.bars.iter_mut().for_each(|x| x.active = true);
    let on = ons(&play(&s, 0.0, 4 * BEAT, 512, &[]));
    assert_eq!(on.iter().map(|e| e.0).collect::<Vec<_>>(), (0..16).map(|k| k * BEAT / 4).collect::<Vec<_>>());
}

#[test]
fn grid_snaps_the_offsets() {
    let s = Settings { step: 1, free: 0.13, grid: Some(8), ..Settings::default() };
    assert!((s.offset(1) - 0.125 - 1.0).abs() < 1e-12);
    let loose = Settings { grid: None, ..s };
    assert!((loose.offset(1) - 0.13 - 1.0).abs() < 1e-12);
}

#[test]
fn a_gliding_offset_loses_and_repeats_nothing() {
    // The global offset drifts by a tenth of a turn while the notes pass.
    let mut seq = Sequencer::default();
    let mut s = Settings { length: Length::Seconds(0.001), ..Settings::default() };
    let mut out = Output::default();
    let mut on = 0;
    let (blocks, block) = (16 * BEAT / 64, 64);
    for i in 0..blocks {
        s.global = 0.05 * (1.0 - (i as f64 / 120.0).cos());
        out.clear();
        let clock = Clock { sample_rate: RATE, tempo: Some(120.0), playing: true, position: Some((i * block) as f64 / BEAT as f64) };
        seq.process(&s, &clock, block, &[], &mut out);
        on += out.events.iter().filter(|e| e.velocity > 0).count();
    }
    // Four loops of 16 notes. The drift is always slower than the turn, so
    // every note passes the bar exactly once a loop; where it stands at the
    // end decides about the last one.
    assert!((63..=65).contains(&on), "{on}");
}

#[test]
fn the_densest_pattern_stays_within_limits() {
    let mut s = Settings { count: 96, step: 1, loop_beats: 0.25, speed: 1.0, tempo: Some(400.0), length: Length::Seconds(10.0), ..Settings::default() };
    s.note_min = 0;
    s.note_max = 127;
    s.collection = 46;
    for (i, b) in s.bars.iter_mut().enumerate() {
        b.active = true;
        b.channel = i as u8;
    }
    let mut seq = Sequencer::default();
    let mut ev = run(&mut seq, &s, 0.0, 40 * 8192, 8192, &[], true);
    ev.extend(run(&mut seq, &s, 0.0, 64, 64, &[], false));
    assert_paired(&ev, true);
}

#[test]
fn a_plucked_note_plays_once_and_ends_by_itself() {
    let s = Settings { length: Length::Seconds(0.5), enabled: 0, ..Settings::default() };
    let mut seq = Sequencer::default();
    seq.pluck(1 << 3);
    // Nothing runs, and the note is one the pattern skips.
    let ev = run(&mut seq, &s, 0.0, 2 * BEAT, 512, &[], false);
    assert_eq!(ev.len(), 2);
    assert_eq!((ev[0].frame, ev[0].velocity > 0, ev[1].frame, ev[1].velocity), (0, true, BEAT, 0));
    // It outlasts the end of the pattern, but not a bypass.
    seq.pluck(1);
    let mut ev = run(&mut seq, &s, 0.0, 512, 512, &[], true);
    ev.extend(run(&mut seq, &s, 0.0, 512, 512, &[], false));
    assert_eq!(ev.len(), 1);
    ev.extend(run(&mut seq, &Settings { bypass: true, ..s }, 0.0, 512, 512, &[], false));
    assert_paired(&ev, true);
}
