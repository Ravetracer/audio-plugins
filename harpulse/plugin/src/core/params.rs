//! What the parameters mean; the table of them is `table.rs`, one per plugin.
//! **Ids and names are permanent**: hosts keep the ids in
//! projects and automation, and presets and states name a parameter by
//! [`key`], which comes from its name.
//!
//! A list parameter holds the position in its list (`harpulse_engine::tables`,
//! which only ever grow at the end).

use std::sync::OnceLock;

use aura::prelude::*;
use harpulse_engine::BARS;
use harpulse_engine::bowls::{self, Rings};
use harpulse_engine::life;
use harpulse_engine::patterns::{Plan, When};
use harpulse_engine::rain::{Answer, Resonance, Weather};
use harpulse_engine::seq::{Bar, Length, Settings};
use harpulse_engine::shapes::{self, Answer as Relay, Hits};
use harpulse_engine::snow::{self, Plough};
use harpulse_engine::tables::{
    self, ANSWERS, COLLECTIONS, GRIDS, LAPS, LASTS, LENGTHS, LIFE_REPEATS, LIFE_STEPS, LOOPS, NOTE_GRIDS, NOTE_NAMES, OCTAVES, PLOUGH_TIMES,
    PLOUGHS, REPEATS, SCALES, STEPS,
};
use harpulse_engine::wheels::{self, Ink};

use crate::bank;
pub use crate::table::PluginParams;

#[allow(dead_code)]
pub mod id {
    pub const COLLECTION: u32 = 1;
    pub const USE_INPUT: u32 = 2;
    pub const ROOT: u32 = 3;
    pub const SCALE: u32 = 4;
    pub const SPEED: u32 = 5;
    pub const STEP: u32 = 6;
    pub const FREE: u32 = 7;
    pub const EVEN: u32 = 8;
    pub const GLOBAL: u32 = 9;
    pub const GRID_ON: u32 = 10;
    pub const GRID: u32 = 11;
    pub const COUNT: u32 = 12;
    pub const SECONDS: u32 = 13;
    pub const LENGTH_LOOP: u32 = 14;
    pub const LENGTH: u32 = 15;
    pub const LOOP: u32 = 16;
    pub const PROBABILITY: u32 = 17;
    pub const HOST_TEMPO: u32 = 18;
    pub const TEMPO: u32 = 19;
    pub const TRANSPOSE: u32 = 20;
    pub const LINK: u32 = 21;
    pub const PLAY: u32 = 22;
    pub const INVERT: u32 = 23;
    pub const KEYBOARD: u32 = 24;
    pub const RETRIGGER: u32 = 25;
    pub const NOTE_MIN: u32 = 26;
    pub const LINK_RANGE: u32 = 27;
    pub const NOTE_MAX: u32 = 28;
    pub const RANDOM_VELOCITY: u32 = 29;
    pub const VEL_MIN: u32 = 30;
    pub const VEL_MAX: u32 = 31;
    pub const BYPASS: u32 = 32;
    pub const SIXTEEN: u32 = 33;
    pub const BAR_ON: u32 = 40;
    pub const BAR_CHANNEL: u32 = 50;
    pub const BAR_OCTAVE: u32 = 60;
    pub const BAR_RANDOM: u32 = 70;
    pub const REVISION: u32 = 90;
    pub const GRAVITY: u32 = 100;
    pub const TILT: u32 = 101;
    pub const WIND: u32 = 102;
    pub const BOUNCE: u32 = 103;
    pub const QUANTIZE: u32 = 104;
    pub const NOTE_GRID: u32 = 105;
    pub const FRESH: u32 = 106;
    pub const ANSWER: u32 = 107;
    pub const ANSWER_TIME: u32 = 108;
    pub const ANSWER_STRENGTH: u32 = 109;
    pub const SNOWFALL: u32 = 110;
    pub const FLAKE_SIZE: u32 = 111;
    pub const FALL_SPEED: u32 = 112;
    pub const SPEED_SPREAD: u32 = 113;
    pub const FLUTTER: u32 = 114;
    pub const SNOW_WIND: u32 = 115;
    pub const GUSTS: u32 = 116;
    pub const MUFFLE: u32 = 117;
    pub const PLOUGH: u32 = 118;
    pub const PLOUGH_TIME: u32 = 119;
    pub const PLOUGH_PLAYS: u32 = 120;
    pub const SNOW_REPEAT: u32 = 121;
    pub const SNOW_CHANNEL: u32 = 122;
    pub const PLOUGH_CHANNEL: u32 = 123;
    pub const LIFE_WAY: u32 = 124;
    pub const LIFE_STEP: u32 = 125;
    pub const COLUMNS: u32 = 126;
    pub const ROWS: u32 = 127;
    pub const HOLD: u32 = 128;
    pub const LIFE_END: u32 = 129;
    pub const LIFE_REPEAT: u32 = 130;
    pub const LIFE_CHANNEL: u32 = 134;
    pub const POOLS: u32 = 180;
    pub const SWIRLS: u32 = 186;
    pub const CURRENT: u32 = 187;
    pub const BOWL_SIZE: u32 = 188;
    pub const CLINK: u32 = 192;
    pub const POOL_CHANNEL: u32 = 195;
    pub const LAST_CHANNEL: u32 = 199;
    pub const BOWLS_REPEAT: u32 = 204;
    pub const CIRCLES: u32 = 210;
    pub const KIND_CHANNEL: u32 = 216;
    pub const LAST_KIND_CHANNEL: u32 = 221;
    pub const SHAPE_SIZE: u32 = 222;
    pub const SHAPE_SPEED: u32 = 223;
    pub const SPIN: u32 = 224;
    pub const HITS: u32 = 227;
    pub const RELAY: u32 = 228;
    pub const SHAPES_REPEAT: u32 = 231;
    pub const LAP: u32 = 240;
    pub const INK_LASTS: u32 = 241;
    pub const INK_NOTES: u32 = 242;
    /// The first pen's; those of the next are ten further on.
    pub const PEN_ON: u32 = 250;
    pub const PEN_WHEEL: u32 = 251;
    pub const PEN_DISTANCE: u32 = 252;
    pub const PEN_ANGLE: u32 = 253;
    pub const PEN_HOOPS: u32 = 254;
    pub const PEN_INK: u32 = 255;
    pub const PEN_OCTAVE: u32 = 256;
    pub const PEN_CHANNEL: u32 = 257;
    pub const LAST_PEN: u32 = 289;
    pub const PATTERN: u32 = 200;
    pub const ADVANCE: u32 = 201;
    pub const WHEN: u32 = 202;
    pub const START_OVER: u32 = 203;
}

/// Bar `b`'s parameter of the kind that starts at `first` (`id::BAR_ON`, ...):
/// the eight of old there, those between them a hundred on.
pub fn bar_id(first: u32, b: usize) -> u32 {
    #[allow(clippy::cast_possible_truncation)]
    let b = b.min(BARS - 1) as u32;
    if b < 8 { first + b } else { first + 100 + b - 8 }
}

/// Pen `n`'s parameter of the kind that starts at `first` (`id::PEN_ON`, ...).
pub fn pen_id(first: u32, n: usize) -> u32 {
    first + 10 * u32::try_from(n.min(wheels::PENS - 1)).unwrap_or(0)
}

/// The kind of a pen's parameter, as that of the first pen.
fn pen_kind(id: u32) -> Option<u32> {
    (id::PEN_ON..=id::LAST_PEN).contains(&id).then(|| id::PEN_ON + (id - id::PEN_ON) % 10)
}

/// Which bar's parameter of that kind `id` is.
pub fn bar_of(first: u32, id: u32) -> Option<usize> {
    (0..BARS).find(|b| bar_id(first, *b) == id)
}

fn list(v: f64, len: usize) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let i = v.round().max(0.0) as usize;
    i.min(len.saturating_sub(1))
}

fn find<T>(items: &[T], text: &str, name: impl Fn(&T) -> String) -> Option<f64> {
    let t = text.trim();
    #[allow(clippy::cast_precision_loss)]
    items.iter().position(|i| name(i).eq_ignore_ascii_case(t)).map(|i| i as f64)
}

fn part(n: u16, d: u16) -> String {
    format!("{n}/{d}")
}

/// When strings that touch answer, in the engine's order.
const WAYS: [&str; 2] = ["Sweep", "Births"];
const RINGS: [&str; 3] = ["Both bowls", "The smaller", "The bigger"];
const HITS: [&str; 3] = ["Nothing", "Shapes", "Shapes and frame"];
const RELAYS: [&str; 3] = ["Nothing", "The next shape", "On and on"];
const INK_NOTES: [&str; 2] = ["From the middle out", "From the bottom up"];
const INKS: [&str; 3] = ["Silent", "Its own lines", "Every line"];
const ENDS: [&str; 3] = ["Start again", "Sprinkle cells", "Let it end"];
const ANSWER: [&str; 4] = ["Off", "At once", "After a time", "By length"];

/// A part of a whole note as musicians write it: a twelfth is an eighth triplet.
fn note_value(n: u16, of: u16) -> String {
    match (n, of) {
        (1, of) if of % 3 == 0 => format!("1/{} T", of * 2 / 3),
        (3, of) => format!("1/{}.", of / 2),
        _ => part(n, of),
    }
}

/// A loop length in beats, without a fraction it does not have.
fn beats(b: f64) -> String {
    if b == 1.0 { "1 beat".into() } else { format!("{b} beats") }
}

#[allow(clippy::unused_self, clippy::trivially_copy_pass_by_ref)]
impl PluginParams {
    pub fn fmt_collection(&self, v: f64) -> String {
        COLLECTIONS[list(v, COLLECTIONS.len())].name.into()
    }
    pub fn parse_collection(&self, t: &str) -> Option<f64> {
        find(COLLECTIONS, t, |c| c.name.into())
    }
    pub fn fmt_scale(&self, v: f64) -> String {
        SCALES[list(v, SCALES.len())].name.into()
    }
    pub fn parse_scale(&self, t: &str) -> Option<f64> {
        find(SCALES, t, |s| s.name.into())
    }
    pub fn fmt_root(&self, v: f64) -> String {
        NOTE_NAMES[list(v, 12)].into()
    }
    pub fn parse_root(&self, t: &str) -> Option<f64> {
        find(&NOTE_NAMES, t, |n| (*n).into())
    }
    pub fn fmt_step(&self, v: f64) -> String {
        part(1, STEPS[list(v, STEPS.len())])
    }
    pub fn parse_step(&self, t: &str) -> Option<f64> {
        find(STEPS, t, |n| part(1, *n)).or_else(|| find(STEPS, t, ToString::to_string))
    }
    pub fn fmt_grid(&self, v: f64) -> String {
        part(1, GRIDS[list(v, GRIDS.len())])
    }
    pub fn parse_grid(&self, t: &str) -> Option<f64> {
        find(GRIDS, t, |n| part(1, *n)).or_else(|| find(GRIDS, t, ToString::to_string))
    }
    pub fn fmt_note_grid(&self, v: f64) -> String {
        // A twelfth is what musicians call an eighth triplet.
        match NOTE_GRIDS[list(v, NOTE_GRIDS.len())] {
            0 => "Auto".into(),
            n if n % 3 == 0 => format!("1/{} T", n * 2 / 3),
            n => part(1, n),
        }
    }
    pub fn parse_note_grid(&self, t: &str) -> Option<f64> {
        find(NOTE_GRIDS, &t.replace(' ', ""), |n| match n {
            0 => "Auto".into(),
            n if n % 3 == 0 => format!("1/{}T", n * 2 / 3),
            n => part(1, *n),
        })
    }
    pub fn fmt_answer(&self, v: f64) -> String {
        ANSWER[list(v, ANSWER.len())].into()
    }
    pub fn parse_answer(&self, t: &str) -> Option<f64> {
        find(&ANSWER, t, |a| (*a).into())
    }
    pub fn fmt_answer_time(&self, v: f64) -> String {
        let (n, of) = ANSWERS[list(v, ANSWERS.len())];
        note_value(n, of)
    }
    pub fn parse_answer_time(&self, t: &str) -> Option<f64> {
        find(ANSWERS, &t.replace(' ', ""), |(n, of)| note_value(*n, *of).replace(' ', ""))
    }
    pub fn fmt_flakes(&self, v: f64) -> String {
        format!("{v:.2} a beat")
    }
    pub fn parse_flakes(&self, t: &str) -> Option<f64> {
        self.parse_num(t.trim().trim_end_matches("a beat"))
    }
    pub fn fmt_plough(&self, v: f64) -> String {
        match PLOUGHS[list(v, PLOUGHS.len())] {
            0 => "Only by hand".into(),
            1 => "By chance".into(),
            n => format!("Every {n} beats"),
        }
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn parse_plough(&self, t: &str) -> Option<f64> {
        find(&(0..PLOUGHS.len()).collect::<Vec<_>>(), t, |i| self.fmt_plough(*i as f64))
    }
    pub fn fmt_plough_time(&self, v: f64) -> String {
        beats(PLOUGH_TIMES[list(v, PLOUGH_TIMES.len())].into())
    }
    pub fn parse_plough_time(&self, t: &str) -> Option<f64> {
        find(PLOUGH_TIMES, t, |n| beats(f64::from(*n)))
    }
    pub fn fmt_repeat(&self, v: f64) -> String {
        match REPEATS[list(v, REPEATS.len())] {
            0 => "Never".into(),
            n => format!("Every {n} beats"),
        }
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn parse_repeat(&self, t: &str) -> Option<f64> {
        find(&(0..REPEATS.len()).collect::<Vec<_>>(), t, |i| self.fmt_repeat(*i as f64))
    }
    pub fn fmt_rings(&self, v: f64) -> String {
        RINGS[list(v, RINGS.len())].into()
    }
    pub fn parse_rings(&self, t: &str) -> Option<f64> {
        find(&RINGS, t, |a| (*a).into())
    }
    pub fn fmt_hits(&self, v: f64) -> String {
        HITS[list(v, HITS.len())].into()
    }
    pub fn parse_hits(&self, t: &str) -> Option<f64> {
        find(&HITS, t, |a| (*a).into())
    }
    pub fn fmt_relay(&self, v: f64) -> String {
        RELAYS[list(v, RELAYS.len())].into()
    }
    pub fn parse_relay(&self, t: &str) -> Option<f64> {
        find(&RELAYS, t, |a| (*a).into())
    }
    pub fn fmt_lap(&self, v: f64) -> String {
        beats(LAPS[list(v, LAPS.len())].into())
    }
    pub fn parse_lap(&self, t: &str) -> Option<f64> {
        let t = t.trim().trim_end_matches("beats").trim_end_matches("beat");
        find(LAPS, t, ToString::to_string)
    }
    pub fn fmt_last(&self, v: f64) -> String {
        match LASTS[list(v, LASTS.len())] {
            0 => "Until it closes".into(),
            1 => "1 lap".into(),
            n => format!("{n} laps"),
        }
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn parse_last(&self, t: &str) -> Option<f64> {
        let whole = |i: &usize| self.fmt_last(*i as f64);
        let all: Vec<_> = (0..LASTS.len()).collect();
        find(&all, t, whole).or_else(|| find(LASTS, t, ToString::to_string).filter(|n| *n > 0.0))
    }
    pub fn fmt_teeth(&self, v: f64) -> String {
        format!("{} teeth", wheels::TEETH[list(v, wheels::TEETH.len())])
    }
    pub fn parse_teeth(&self, t: &str) -> Option<f64> {
        find(&wheels::TEETH, t.trim().trim_end_matches("teeth"), ToString::to_string)
    }
    pub fn fmt_ink_notes(&self, v: f64) -> String {
        INK_NOTES[list(v, INK_NOTES.len())].into()
    }
    pub fn parse_ink_notes(&self, t: &str) -> Option<f64> {
        find(&INK_NOTES, t, |a| (*a).into())
    }
    pub fn fmt_ink(&self, v: f64) -> String {
        INKS[list(v, INKS.len())].into()
    }
    pub fn parse_ink(&self, t: &str) -> Option<f64> {
        find(&INKS, t, |a| (*a).into())
    }
    pub fn fmt_way(&self, v: f64) -> String {
        WAYS[list(v, WAYS.len())].into()
    }
    pub fn parse_way(&self, t: &str) -> Option<f64> {
        find(&WAYS, t, |a| (*a).into())
    }
    pub fn fmt_life_step(&self, v: f64) -> String {
        match LIFE_STEPS[list(v, LIFE_STEPS.len())] {
            n if n % 3 == 0 => format!("1/{} T", n * 2 / 3),
            n => part(1, n),
        }
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn parse_life_step(&self, t: &str) -> Option<f64> {
        find(&(0..LIFE_STEPS.len()).collect::<Vec<_>>(), &t.replace(' ', ""), |i| self.fmt_life_step(*i as f64).replace(' ', ""))
    }
    pub fn fmt_end(&self, v: f64) -> String {
        ENDS[list(v, ENDS.len())].into()
    }
    pub fn parse_end(&self, t: &str) -> Option<f64> {
        find(&ENDS, t, |a| (*a).into())
    }
    pub fn fmt_life_repeat(&self, v: f64) -> String {
        match LIFE_REPEATS[list(v, LIFE_REPEATS.len())] {
            0 => "Never".into(),
            n => format!("Every {n}"),
        }
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn parse_life_repeat(&self, t: &str) -> Option<f64> {
        find(&(0..LIFE_REPEATS.len()).collect::<Vec<_>>(), t, |i| self.fmt_life_repeat(*i as f64))
    }
    pub fn fmt_degrees(&self, v: f64) -> String {
        format!("{v:.1}\u{b0}").replace("-0.0", "0.0")
    }
    pub fn parse_degrees(&self, t: &str) -> Option<f64> {
        self.parse_num(t.trim().trim_end_matches('\u{b0}'))
    }
    pub fn fmt_loop(&self, v: f64) -> String {
        beats(LOOPS[list(v, LOOPS.len())])
    }
    pub fn parse_loop(&self, t: &str) -> Option<f64> {
        let n: f64 = t.trim().trim_end_matches("beats").trim_end_matches("beat").trim().parse().ok()?;
        #[allow(clippy::cast_precision_loss)]
        LOOPS.iter().position(|b| (b - n).abs() < 1e-6).map(|i| i as f64)
    }
    pub fn fmt_length(&self, v: f64) -> String {
        let (n, d) = LENGTHS[list(v, LENGTHS.len())];
        part(n, d)
    }
    pub fn parse_length(&self, t: &str) -> Option<f64> {
        find(LENGTHS, t, |(n, d)| part(*n, *d))
    }
    pub fn fmt_offset(&self, v: f64) -> String {
        format!("{v:.3}")
    }
    pub fn fmt_tempo(&self, v: f64) -> String {
        format!("{v:.2}")
    }
    pub fn parse_num(&self, t: &str) -> Option<f64> {
        t.trim().replace(',', ".").parse().ok().filter(|v: &f64| v.is_finite())
    }
    pub fn fmt_seconds(&self, v: f64) -> String {
        format!("{v:.3} s")
    }
    pub fn parse_seconds(&self, t: &str) -> Option<f64> {
        let t = t.trim();
        if let Some(ms) = t.strip_suffix("ms") {
            return self.parse_num(ms).map(|v| v / 1000.0);
        }
        self.parse_num(t.trim_end_matches('s'))
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn fmt_pattern(&self, v: f64) -> String {
        bank::letter((v.round() as usize).max(1) - 1)
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn parse_pattern(&self, t: &str) -> Option<f64> {
        bank::parse_letter(t).map(|n| (n + 1) as f64)
    }
    pub fn fmt_when(&self, v: f64) -> String {
        WHENS[list(v, WHENS.len())].into()
    }
    pub fn parse_when(&self, t: &str) -> Option<f64> {
        find(&WHENS, t, |w| (*w).into())
    }
    pub fn fmt_note(&self, v: f64) -> String {
        #[allow(clippy::cast_possible_truncation)]
        tables::note_name(list(v, 128) as u8)
    }
    pub fn parse_note(&self, t: &str) -> Option<f64> {
        tables::parse_note(t).map(f64::from)
    }
    pub fn fmt_transpose(&self, v: f64) -> String {
        format!("{:+} st", v.round() * 12.0).replace("+0", "0").replace("-0", "0")
    }
    pub fn parse_transpose(&self, t: &str) -> Option<f64> {
        self.parse_num(t.trim().trim_end_matches("st")).map(|v| v / 12.0)
    }
    /// Shown as it plays: the nearest octave.
    pub fn fmt_octave(&self, v: f64) -> String {
        format!("{:+} st", octave(v)).replace("+0", "0")
    }
    pub fn parse_octave(&self, t: &str) -> Option<f64> {
        self.parse_num(t.trim().trim_end_matches("st"))
    }

    pub fn bar(&self, b: usize) -> (&BoolParam, &IntParam, &IntParam, &BoolParam) {
        match b {
            0 => (&self.bar1_on, &self.bar1_channel, &self.bar1_octave, &self.bar1_random),
            1 => (&self.bar2_on, &self.bar2_channel, &self.bar2_octave, &self.bar2_random),
            2 => (&self.bar3_on, &self.bar3_channel, &self.bar3_octave, &self.bar3_random),
            3 => (&self.bar4_on, &self.bar4_channel, &self.bar4_octave, &self.bar4_random),
            4 => (&self.bar5_on, &self.bar5_channel, &self.bar5_octave, &self.bar5_random),
            5 => (&self.bar6_on, &self.bar6_channel, &self.bar6_octave, &self.bar6_random),
            6 => (&self.bar7_on, &self.bar7_channel, &self.bar7_octave, &self.bar7_random),
            7 => (&self.bar8_on, &self.bar8_channel, &self.bar8_octave, &self.bar8_random),
            8 => (&self.half1_on, &self.half1_channel, &self.half1_octave, &self.half1_random),
            9 => (&self.half2_on, &self.half2_channel, &self.half2_octave, &self.half2_random),
            10 => (&self.half3_on, &self.half3_channel, &self.half3_octave, &self.half3_random),
            11 => (&self.half4_on, &self.half4_channel, &self.half4_octave, &self.half4_random),
            12 => (&self.half5_on, &self.half5_channel, &self.half5_octave, &self.half5_random),
            13 => (&self.half6_on, &self.half6_channel, &self.half6_octave, &self.half6_random),
            14 => (&self.half7_on, &self.half7_channel, &self.half7_octave, &self.half7_random),
            _ => (&self.half8_on, &self.half8_channel, &self.half8_octave, &self.half8_random),
        }
    }

    /// What is in the wheels.
    pub fn pens(&self) -> [wheels::Pen; wheels::PENS] {
        let on = [&self.pen1_on, &self.pen2_on, &self.pen3_on, &self.pen4_on];
        let teeth = [&self.pen1_wheel, &self.pen2_wheel, &self.pen3_wheel, &self.pen4_wheel];
        let far = [&self.pen1_distance, &self.pen2_distance, &self.pen3_distance, &self.pen4_distance];
        let turn = [&self.pen1_angle, &self.pen2_angle, &self.pen3_angle, &self.pen4_angle];
        let hoops = [&self.pen1_hoops, &self.pen2_hoops, &self.pen3_hoops, &self.pen4_hoops];
        let ink = [&self.pen1_ink, &self.pen2_ink, &self.pen3_ink, &self.pen4_ink];
        std::array::from_fn(|n| wheels::Pen {
            on: on[n].value(),
            teeth: wheels::TEETH[teeth[n].value_usize().min(wheels::TEETH.len() - 1)],
            far: far[n].effective_target() / 100.0,
            turn: turn[n].effective_target() / 360.0,
            hoops: hoops[n].value(),
            ink: [Ink::Silent, Ink::Own, Ink::Every][ink[n].value_usize().min(INKS.len() - 1)],
        })
    }

    /// The scale's steps, from the table or the scale keyboard.
    pub fn scale_mask(&self) -> u16 {
        let i = self.scale.value_usize().min(SCALES.len() - 1);
        if i == tables::SCALE_CUSTOM { self.shared.custom_scale() } else { SCALES[i].mask }
    }

    /// What the sequencer needs for a block. Audio thread: no locks.
    pub fn settings(&self) -> Settings {
        let pick = |p: &IntParam, len: usize| p.value_usize().min(len - 1);
        #[allow(clippy::cast_possible_truncation)]
        let bars = std::array::from_fn(|b| {
            let (on, channel, oct, random) = self.bar(b);
            Bar {
                active: on.value() && (b < 8 || self.sixteen.value()),
                channel: channel.value_u8().clamp(1, 16) - 1,
                octave: octave(oct.value_f64()),
                random: random.value(),
                pool: self.shared.octave_pool(b),
            }
        });
        let note_grid = match NOTE_GRIDS[pick(&self.note_grid, NOTE_GRIDS.len())] {
            0 => None,
            n => Some(4.0 / f64::from(n)),
        };
        #[allow(clippy::cast_possible_truncation)]
        Settings {
            mode: self.shared.mode(),
            weather: Weather {
                gravity: self.gravity.effective_target() / 100.0,
                tilt: self.tilt.effective_target(),
                wind: self.wind.effective_target() / 100.0,
                bounce: self.bounce.effective_target() / 100.0,
                quantize: self.quantize.effective_target() / 100.0,
                grid: note_grid,
                fresh: self.fresh.value(),
                resonance: Resonance {
                    answer: match pick(&self.answer, ANSWER.len()) {
                        0 => Answer::Never,
                        1 => Answer::AtOnce,
                        2 => Answer::Later,
                        _ => Answer::ByLength,
                    },
                    time: {
                        let (n, of) = ANSWERS[pick(&self.answer_time, ANSWERS.len())];
                        4.0 * f64::from(n) / f64::from(of)
                    },
                    strength: self.answer_strength.effective_target() / 100.0,
                },
            },
            snow: snow::Weather {
                seed: self.shared.snow_seed(),
                rate: self.snowfall.effective_target(),
                size: self.flake_size.effective_target() / 100.0,
                fall: self.fall_speed.effective_target() / 100.0,
                spread: self.speed_spread.effective_target() / 100.0,
                flutter: self.flutter.effective_target() / 100.0,
                wind: self.snow_wind.effective_target() / 100.0,
                gusts: self.gusts.effective_target() / 100.0,
                quantize: self.quantize.effective_target() / 100.0,
                grid: note_grid,
                repeat: Some(REPEATS[pick(&self.snow_repeat, REPEATS.len())]).filter(|n| *n > 0),
                fresh: self.fresh.value(),
                muffle: self.muffle.effective_target() / 100.0,
                plough: match PLOUGHS[pick(&self.plough, PLOUGHS.len())] {
                    0 => Plough::Never,
                    1 => Plough::Chance,
                    n => Plough::Every(n),
                },
                time: PLOUGH_TIMES[pick(&self.plough_time, PLOUGH_TIMES.len())].into(),
                plays: self.plough_plays.value(),
            },
            snow_channels: [&self.snow_channel, &self.plough_channel].map(|c| c.value_u8().clamp(1, 16) - 1),
            life: life::Rules {
                way: if pick(&self.life_way, WAYS.len()) == 0 { life::Way::Sweep } else { life::Way::Births },
                step: 4.0 / f64::from(LIFE_STEPS[pick(&self.life_step, LIFE_STEPS.len())]),
                rows: self.rows.value_usize(),
                columns: self.columns.value_usize(),
                hold: self.hold.value(),
                end: match pick(&self.life_end, ENDS.len()) {
                    0 => life::End::Again,
                    1 => life::End::Sprinkle,
                    _ => life::End::Rest,
                },
                repeat: Some(LIFE_REPEATS[pick(&self.life_repeat, LIFE_REPEATS.len())]).filter(|n| *n > 0),
                most: self.most_notes.value_usize(),
                fade: self.fade.effective_target() / 100.0,
                join: self.join.value(),
                fresh: self.fresh.value(),
                ..life::Rules::default()
            },
            life_channel: self.life_channel.value_u8().clamp(1, 16) - 1,
            bowls: bowls::Rules {
                seed: self.shared.water_seed(),
                pools: self.pools.value_usize(),
                count: [&self.pool1_bowls, &self.pool2_bowls, &self.pool3_bowls, &self.pool4_bowls, &self.pool5_bowls].map(IntParam::value_usize),
                size: self.bowl_size.effective_target() / 100.0,
                sorted: self.sorted.value(),
                swirls: self.swirls.value_usize(),
                current: self.current.effective_target() / 100.0,
                wander: self.wander.effective_target() / 100.0,
                attraction: self.attraction.effective_target() / 100.0,
                rebound: self.rebound.effective_target() / 100.0,
                rings: [Rings::Both, Rings::Smaller, Rings::Bigger][pick(&self.clink, RINGS.len())],
                rim: self.rim.value(),
                quantize: self.quantize.effective_target() / 100.0,
                grid: note_grid,
                repeat: Some(REPEATS[pick(&self.bowls_repeat, REPEATS.len())]).filter(|n| *n > 0),
                fresh: self.fresh.value(),
            },
            pool_channels: [&self.pool1_channel, &self.pool2_channel, &self.pool3_channel, &self.pool4_channel, &self.pool5_channel]
                .map(|c| c.value_u8().clamp(1, 16) - 1),
            shapes: shapes::Rules {
                seed: self.shared.shape_seed(),
                count: [&self.circles, &self.triangles, &self.squares, &self.pentagons, &self.hexagons, &self.stars].map(IntParam::value_usize),
                size: self.shape_size.effective_target() / 100.0,
                speed: self.shape_speed.effective_target() / 100.0,
                spin: self.spin.effective_target() / 100.0,
                bend: self.bend.effective_target() / 100.0,
                hits: [Hits::Never, Hits::Shapes, Hits::All][pick(&self.hits, HITS.len())],
                answer: [Relay::Never, Relay::Next, Relay::On][pick(&self.relay, RELAYS.len())],
                pace: self.line_speed.effective_target() / 100.0,
                strength: self.line_strength.effective_target() / 100.0,
                chance: self.probability.effective_target() / 100.0,
                quantize: self.quantize.effective_target() / 100.0,
                grid: note_grid,
                repeat: Some(REPEATS[pick(&self.shapes_repeat, REPEATS.len())]).filter(|n| *n > 0),
                fresh: self.fresh.value(),
            },
            corner_step: i32::try_from(self.corner_step.value()).unwrap_or(0),
            kind_channels: [
                &self.circle_channel,
                &self.triangle_channel,
                &self.square_channel,
                &self.pentagon_channel,
                &self.hexagon_channel,
                &self.star_channel,
            ]
            .map(|c| c.value_u8().clamp(1, 16) - 1),
            wheels: wheels::Rules {
                pens: self.pens(),
                lap: LAPS[pick(&self.lap, LAPS.len())].into(),
                rising: pick(&self.ink_notes, INK_NOTES.len()) == 1,
                last: Some(LASTS[pick(&self.ink_lasts, LASTS.len())]).filter(|n| *n > 0),
                chance: self.probability.effective_target() / 100.0,
                quantize: self.quantize.effective_target() / 100.0,
                grid: note_grid,
            },
            pen_channels: [&self.pen1_channel, &self.pen2_channel, &self.pen3_channel, &self.pen4_channel]
                .map(|c| c.value_u8().clamp(1, 16) - 1),
            pen_octaves: [&self.pen1_octave, &self.pen2_octave, &self.pen3_octave, &self.pen4_octave].map(|o| o.value() as i8),
            bypass: self.bypass.value(),
            play: self.play.value(),
            tails: crate::settings::tails(),
            link: self.link.value(),
            keyboard: self.keyboard.value(),
            retrigger: self.retrigger.value(),
            invert: self.invert.value(),
            use_input: self.use_input.value(),
            collection: pick(&self.collection, COLLECTIONS.len()),
            root: self.root.value_u8() % 12,
            scale: self.scale_mask(),
            speed: self.speed.effective_target(),
            step: STEPS[pick(&self.step, STEPS.len())],
            free: self.free.effective_target(),
            even: self.even.effective_target(),
            global: self.global.effective_target(),
            grid: self.grid_on.value().then(|| GRIDS[pick(&self.grid, GRIDS.len())]),
            count: self.count.value_usize(),
            length: if self.length_loop.value() {
                let (n, d) = LENGTHS[pick(&self.length, LENGTHS.len())];
                Length::Loop(f64::from(n) / f64::from(d))
            } else {
                Length::Seconds(self.seconds.effective_target())
            },
            loop_beats: LOOPS[pick(&self.loop_length, LOOPS.len())],
            probability: self.probability.effective_target() / 100.0,
            tempo: (!self.host_tempo.value()).then(|| self.tempo.effective_target()),
            transpose: self.transpose.value_i32() as i16 * 12,
            note_min: self.note_min.value_u8().min(127),
            note_max: self.note_max.value_u8().min(127),
            link_range: self.link_range.value(),
            random_velocity: self.random_velocity.value(),
            vel_min: self.vel_min.value_u8(),
            vel_max: self.vel_max.value_u8(),
            bars,
            enabled: self.shared.enabled(),
        }
    }
}

impl PluginParams {
    /// How the patterns follow each other, with this many beats to the bar. Audio thread: no
    /// locks.
    pub fn plan(&self, bar: f64) -> Plan {
        Plan {
            turns: std::array::from_fn(|n| self.shared.turn(n)),
            advance: self.advance.value(),
            when: When::ALL[self.when.value_usize().min(When::ALL.len() - 1)],
            start_over: self.start_over.value(),
            bar,
        }
    }
}

const WHENS: [&str; 4] = ["At once", "On the next beat", "On the next bar", "At its end"];

/// A bar's octave from its parameter: the nearest of [`OCTAVES`].
pub fn octave(v: f64) -> i16 {
    #[allow(clippy::cast_possible_truncation)]
    let o = (v / 12.0).round() as i16 * 12;
    o.clamp(OCTAVES[0], OCTAVES[OCTAVES.len() - 1])
}

pub fn infos() -> &'static [ParamInfo] {
    static INFOS: OnceLock<Vec<ParamInfo>> = OnceLock::new();
    INFOS.get_or_init(<PluginParams as Params>::param_infos_static)
}

pub fn info(id: u32) -> Option<&'static ParamInfo> {
    if is_prop(id) { prop::info(id) } else { infos().iter().find(|i| i.id == id) }
}

/// Not a parameter but a setting of something selected in the picture. The
/// editor treats them alike; the host knows nothing of these.
pub fn is_prop(id: u32) -> bool {
    id >= crate::scene::PROPS
}

/// Those settings: the patterns' own, or what the picture has.
pub mod prop {
    use super::{ParamInfo, PluginParams, bank};
    use crate::scene;

    pub fn info(id: u32) -> Option<&'static ParamInfo> {
        if bank::is_ours(id) { bank::info(id) } else { scene::info(id) }
    }
    pub fn value(p: &PluginParams, id: u32) -> f64 {
        if bank::is_ours(id) { bank::value(p, id) } else { scene::value(p, id) }
    }
    pub fn text(p: &PluginParams, id: u32) -> String {
        if bank::is_ours(id) { bank::text(p, id) } else { scene::text(p, id) }
    }
    pub fn parse(id: u32, text: &str) -> Option<f64> {
        if bank::is_ours(id) { bank::parse(id, text) } else { scene::parse(id, text) }
    }
    pub fn put(p: &PluginParams, id: u32, v: f64) {
        if bank::is_ours(id) { bank::set(p, id, v) } else { scene::put(p, id, v) }
    }
    pub fn entries(id: u32) -> Vec<(f64, String)> {
        if bank::is_ours(id) { bank::entries(id) } else { scene::entries(id) }
    }
}

/// A parameter's name in presets and states: "Free Offset" is `free-offset`.
pub fn key(info: &ParamInfo) -> String {
    info.name.to_ascii_lowercase().replace(' ', "-")
}

/// Not part of a preset, a pattern or an undo step: what belongs to the
/// session rather than to the music.
pub fn is_session(id: u32) -> bool {
    matches!(id, id::BYPASS | id::PLAY | id::LINK | id::REVISION) || (id::PATTERN..=id::START_OVER).contains(&id)
}

/// The entries of a list parameter, in the parameter's order from its
/// minimum, or nothing for a plain number.
pub fn entries(p: &PluginParams, id: u32) -> Vec<(f64, String)> {
    if is_prop(id) {
        return prop::entries(id);
    }
    let kind = pen_kind(id).unwrap_or(id);
    let count = match kind {
        id::COLLECTION
        | id::ROOT
        | id::SCALE
        | id::STEP
        | id::GRID
        | id::LENGTH
        | id::LOOP
        | id::TRANSPOSE
        | id::NOTE_GRID
        | id::ANSWER
        | id::ANSWER_TIME
        | id::PLOUGH
        | id::PLOUGH_TIME
        | id::SNOW_REPEAT
        | id::SNOW_CHANNEL
        | id::PLOUGH_CHANNEL
        | id::LIFE_WAY
        | id::LIFE_STEP
        | id::LIFE_END
        | id::LIFE_REPEAT
        | id::LIFE_CHANNEL
        | id::CLINK
        | id::POOL_CHANNEL..=id::LAST_CHANNEL
        | id::BOWLS_REPEAT
        | id::KIND_CHANNEL..=id::LAST_KIND_CHANNEL
        | id::HITS
        | id::RELAY
        | id::SHAPES_REPEAT
        | id::PEN_WHEEL
        | id::PEN_INK
        | id::PEN_CHANNEL
        | id::LAP
        | id::INK_LASTS
        | id::INK_NOTES
        | id::PATTERN
        | id::WHEN => {
            let Some(i) = info(id) else { return Vec::new() };
            #[allow(clippy::cast_possible_truncation)]
            let (a, b) = (i.range.min() as i32, i.range.max() as i32);
            (a..=b).map(f64::from).collect::<Vec<_>>()
        }
        _ if bar_of(id::BAR_OCTAVE, id).is_some() => OCTAVES.iter().map(|o| f64::from(*o)).collect(),
        _ if bar_of(id::BAR_CHANNEL, id).is_some() => (1..=16).map(f64::from).collect(),
        _ => return Vec::new(),
    };
    count.into_iter().map(|v| (v, p.format_value(id, v).unwrap_or_default())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ranges in the attributes are literals; the lists are not.
    #[test]
    fn ranges_match_the_lists() {
        for (id, len) in [
            (id::COLLECTION, COLLECTIONS.len()),
            (id::SCALE, SCALES.len()),
            (id::STEP, STEPS.len()),
            (id::GRID, GRIDS.len()),
            (id::LOOP, LOOPS.len()),
            (id::LENGTH, LENGTHS.len()),
            (id::NOTE_GRID, NOTE_GRIDS.len()),
            (id::ANSWER, ANSWER.len()),
            (id::ANSWER_TIME, ANSWERS.len()),
            (id::PLOUGH, PLOUGHS.len()),
            (id::PLOUGH_TIME, PLOUGH_TIMES.len()),
            (id::SNOW_REPEAT, REPEATS.len()),
            (id::LIFE_WAY, WAYS.len()),
            (id::LIFE_STEP, LIFE_STEPS.len()),
            (id::LIFE_END, ENDS.len()),
            (id::LIFE_REPEAT, LIFE_REPEATS.len()),
            (id::CLINK, RINGS.len()),
            (id::BOWLS_REPEAT, REPEATS.len()),
            (id::HITS, HITS.len()),
            (id::RELAY, RELAYS.len()),
            (id::SHAPES_REPEAT, REPEATS.len()),
            (id::LAP, LAPS.len()),
            (id::INK_LASTS, LASTS.len()),
            (id::INK_NOTES, INK_NOTES.len()),
            (id::PEN_WHEEL, wheels::TEETH.len()),
            (pen_id(id::PEN_WHEEL, 3), wheels::TEETH.len()),
            (id::PEN_INK, INKS.len()),
        ] {
            assert_eq!(info(id).unwrap().range.max(), (len - 1) as f64, "parameter {id}");
        }
    }

    #[test]
    fn values_read_back_from_their_text() {
        let p = PluginParams::default();
        for i in infos() {
            for n in 0..=20 {
                let v = i.range.denormalize(f64::from(n) / 20.0);
                let t = p.format_value(i.id, v).unwrap();
                let back = p.parse_value(i.id, &t).unwrap_or_else(|| panic!("{}: {t:?}", i.name));
                assert_eq!(p.format_value(i.id, back).unwrap(), t, "{}", i.name);
            }
        }
    }

    #[test]
    fn keys_are_unique() {
        let mut k: Vec<_> = infos().iter().map(key).collect();
        let n = k.len();
        k.sort();
        k.dedup();
        assert_eq!(k.len(), n);
    }

    #[test]
    fn bars_in_between_need_the_switch() {
        let p = PluginParams::default();
        p.set_plain(bar_id(id::BAR_ON, 9), 1.0);
        assert_eq!(bar_of(id::BAR_ON, 141), Some(9));
        assert_eq!(bar_of(id::BAR_ON, 48), None);
        assert!(!p.settings().bars[9].active);
        p.set_plain(id::SIXTEEN, 1.0);
        assert!(p.settings().bars[9].active && !p.settings().bars[1].active);
    }
}
