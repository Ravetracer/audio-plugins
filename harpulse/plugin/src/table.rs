//! The parameters. Ids and names are permanent; see `core/params.rs`.

use std::sync::Arc;

use aura::prelude::*;

use crate::shared::Shared;

#[derive(Params)]
pub struct PluginParams {
    #[param(id = 1, name = "Tuning", group = "Tuning", range = "discrete(0, 63)", default = 0, format = "fmt_collection", parse = "parse_collection")]
    pub collection: IntParam,
    #[param(id = 2, name = "Held Notes", group = "Tuning", default = false)]
    pub use_input: BoolParam,
    #[param(id = 3, name = "Key", group = "Tuning", range = "discrete(0, 11)", default = 0, format = "fmt_root", parse = "parse_root")]
    pub root: IntParam,
    #[param(id = 4, name = "Scale", group = "Tuning", range = "discrete(0, 60)", default = 0, format = "fmt_scale", parse = "parse_scale")]
    pub scale: IntParam,
    #[param(id = 12, name = "Strings", group = "Tuning", range = "discrete(1, 96)", default = 24)]
    pub count: IntParam,

    #[param(id = 6, name = "Step", group = "Shape", range = "discrete(0, 27)", default = 0, format = "fmt_step", parse = "parse_step")]
    pub step: IntParam,
    #[param(id = 7, name = "Lean", group = "Shape", range = "linear(-0.5, 0.5)", default = 0.0625, flags = "automatable | modulatable", format = "fmt_offset", parse = "parse_num")]
    pub free: FloatParam,
    #[param(id = 8, name = "Swing", group = "Shape", range = "linear(-0.5, 0.5)", default = 0.0, flags = "automatable | modulatable", format = "fmt_offset", parse = "parse_num")]
    pub even: FloatParam,
    #[param(id = 9, name = "Turn", group = "Shape", range = "linear(0, 1)", default = 0.0, flags = "automatable | modulatable", format = "fmt_offset", parse = "parse_num")]
    pub global: FloatParam,
    #[param(id = 5, name = "Drift", group = "Shape", range = "linear(-1, 1)", default = 0.0, flags = "automatable | modulatable", format = "fmt_offset", parse = "parse_num")]
    pub speed: FloatParam,
    #[param(id = 10, name = "Snap", group = "Shape", default = false)]
    pub grid_on: BoolParam,
    #[param(id = 11, name = "Snap Grid", group = "Shape", range = "discrete(0, 22)", default = 20, format = "fmt_grid", parse = "parse_grid")]
    pub grid: IntParam,

    #[param(id = 16, name = "Climb", group = "Time", range = "discrete(0, 28)", default = 7, format = "fmt_loop", parse = "parse_loop")]
    pub loop_length: IntParam,
    #[param(id = 18, name = "Host Tempo", group = "Time", default = true)]
    pub host_tempo: BoolParam,
    #[param(id = 19, name = "Tempo", group = "Time", range = "linear(20, 400)", default = 120.0, format = "fmt_tempo", parse = "parse_num")]
    pub tempo: FloatParam,
    #[param(id = 13, name = "Ring", group = "Time", range = "log(0.01, 20)", default = 0.5, flags = "automatable | modulatable", format = "fmt_seconds", parse = "parse_seconds")]
    pub seconds: FloatParam,
    #[param(id = 14, name = "Ring in Climbs", group = "Time", default = false)]
    pub length_loop: BoolParam,
    #[param(id = 15, name = "Ring Part", group = "Time", range = "discrete(0, 20)", default = 6, format = "fmt_length", parse = "parse_length")]
    pub length: IntParam,
    #[param(id = 17, name = "Chance", group = "Time", range = "linear(0, 100)", default = 100.0, unit = "%", flags = "automatable | modulatable")]
    pub probability: FloatParam,

    #[param(id = 26, name = "Lowest", group = "Tuning", range = "discrete(0, 127)", default = 36, format = "fmt_note", parse = "parse_note")]
    pub note_min: IntParam,
    #[param(id = 28, name = "Highest", group = "Tuning", range = "discrete(0, 127)", default = 96, format = "fmt_note", parse = "parse_note")]
    pub note_max: IntParam,
    #[param(id = 27, name = "Keep Range", group = "Tuning", default = true)]
    pub link_range: BoolParam,
    #[param(id = 20, name = "Octaves", group = "Tuning", range = "discrete(-2, 2)", default = 0, format = "fmt_transpose", parse = "parse_transpose")]
    pub transpose: IntParam,

    #[param(id = 30, name = "Softest", group = "Touch", range = "discrete(1, 127)", default = 50)]
    pub vel_min: IntParam,
    #[param(id = 31, name = "Hardest", group = "Touch", range = "discrete(1, 127)", default = 100)]
    pub vel_max: IntParam,
    #[param(id = 29, name = "Vary Touch", group = "Touch", default = false)]
    pub random_velocity: BoolParam,

    #[param(id = 21, name = "Follow Host", group = "Play", default = true, chunk = true)]
    pub link: BoolParam,
    #[param(id = 22, name = "Play", group = "Play", default = false, chunk = true)]
    pub play: BoolParam,
    #[param(id = 23, name = "Downwards", group = "Play", default = false, chunk = true)]
    pub invert: BoolParam,
    #[param(id = 24, name = "Keyboard", group = "Play", default = false, chunk = true)]
    pub keyboard: BoolParam,
    #[param(id = 25, name = "Restart", group = "Play", default = false, chunk = true)]
    pub retrigger: BoolParam,
    #[param(id = 32, name = "Bypass", group = "Play", default = false, flags = "automatable | bypass", chunk = true)]
    pub bypass: BoolParam,

    #[param(id = 33, name = "Sixteen Frets", group = "Play", default = false)]
    pub sixteen: BoolParam,
    #[param(id = 40, name = "Fret 1", group = "Fret 1", default = true)]
    pub bar1_on: BoolParam,
    #[param(id = 50, name = "Fret 1 Channel", group = "Fret 1", range = "discrete(1, 16)", default = 1)]
    pub bar1_channel: IntParam,
    #[param(id = 60, name = "Fret 1 Octave", group = "Fret 1", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub bar1_octave: IntParam,
    #[param(id = 70, name = "Fret 1 Any Octave", group = "Fret 1", default = false)]
    pub bar1_random: BoolParam,

    #[param(id = 41, name = "Fret 2", group = "Fret 2", default = false)]
    pub bar2_on: BoolParam,
    #[param(id = 51, name = "Fret 2 Channel", group = "Fret 2", range = "discrete(1, 16)", default = 1)]
    pub bar2_channel: IntParam,
    #[param(id = 61, name = "Fret 2 Octave", group = "Fret 2", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub bar2_octave: IntParam,
    #[param(id = 71, name = "Fret 2 Any Octave", group = "Fret 2", default = false)]
    pub bar2_random: BoolParam,

    #[param(id = 42, name = "Fret 3", group = "Fret 3", default = false)]
    pub bar3_on: BoolParam,
    #[param(id = 52, name = "Fret 3 Channel", group = "Fret 3", range = "discrete(1, 16)", default = 1)]
    pub bar3_channel: IntParam,
    #[param(id = 62, name = "Fret 3 Octave", group = "Fret 3", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub bar3_octave: IntParam,
    #[param(id = 72, name = "Fret 3 Any Octave", group = "Fret 3", default = false)]
    pub bar3_random: BoolParam,

    #[param(id = 43, name = "Fret 4", group = "Fret 4", default = false)]
    pub bar4_on: BoolParam,
    #[param(id = 53, name = "Fret 4 Channel", group = "Fret 4", range = "discrete(1, 16)", default = 1)]
    pub bar4_channel: IntParam,
    #[param(id = 63, name = "Fret 4 Octave", group = "Fret 4", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub bar4_octave: IntParam,
    #[param(id = 73, name = "Fret 4 Any Octave", group = "Fret 4", default = false)]
    pub bar4_random: BoolParam,

    #[param(id = 44, name = "Fret 5", group = "Fret 5", default = false)]
    pub bar5_on: BoolParam,
    #[param(id = 54, name = "Fret 5 Channel", group = "Fret 5", range = "discrete(1, 16)", default = 1)]
    pub bar5_channel: IntParam,
    #[param(id = 64, name = "Fret 5 Octave", group = "Fret 5", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub bar5_octave: IntParam,
    #[param(id = 74, name = "Fret 5 Any Octave", group = "Fret 5", default = false)]
    pub bar5_random: BoolParam,

    #[param(id = 45, name = "Fret 6", group = "Fret 6", default = false)]
    pub bar6_on: BoolParam,
    #[param(id = 55, name = "Fret 6 Channel", group = "Fret 6", range = "discrete(1, 16)", default = 1)]
    pub bar6_channel: IntParam,
    #[param(id = 65, name = "Fret 6 Octave", group = "Fret 6", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub bar6_octave: IntParam,
    #[param(id = 75, name = "Fret 6 Any Octave", group = "Fret 6", default = false)]
    pub bar6_random: BoolParam,

    #[param(id = 46, name = "Fret 7", group = "Fret 7", default = false)]
    pub bar7_on: BoolParam,
    #[param(id = 56, name = "Fret 7 Channel", group = "Fret 7", range = "discrete(1, 16)", default = 1)]
    pub bar7_channel: IntParam,
    #[param(id = 66, name = "Fret 7 Octave", group = "Fret 7", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub bar7_octave: IntParam,
    #[param(id = 76, name = "Fret 7 Any Octave", group = "Fret 7", default = false)]
    pub bar7_random: BoolParam,

    #[param(id = 47, name = "Fret 8", group = "Fret 8", default = false)]
    pub bar8_on: BoolParam,
    #[param(id = 57, name = "Fret 8 Channel", group = "Fret 8", range = "discrete(1, 16)", default = 1)]
    pub bar8_channel: IntParam,
    #[param(id = 67, name = "Fret 8 Octave", group = "Fret 8", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub bar8_octave: IntParam,
    #[param(id = 77, name = "Fret 8 Any Octave", group = "Fret 8", default = false)]
    pub bar8_random: BoolParam,

    /// The frets halfway between the eight: "1+" lies between 1 and 2.
    #[param(id = 140, name = "Fret 1+", group = "Fret 1+", default = false)]
    pub half1_on: BoolParam,
    #[param(id = 150, name = "Fret 1+ Channel", group = "Fret 1+", range = "discrete(1, 16)", default = 1)]
    pub half1_channel: IntParam,
    #[param(id = 160, name = "Fret 1+ Octave", group = "Fret 1+", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub half1_octave: IntParam,
    #[param(id = 170, name = "Fret 1+ Any Octave", group = "Fret 1+", default = false)]
    pub half1_random: BoolParam,

    #[param(id = 141, name = "Fret 2+", group = "Fret 2+", default = false)]
    pub half2_on: BoolParam,
    #[param(id = 151, name = "Fret 2+ Channel", group = "Fret 2+", range = "discrete(1, 16)", default = 1)]
    pub half2_channel: IntParam,
    #[param(id = 161, name = "Fret 2+ Octave", group = "Fret 2+", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub half2_octave: IntParam,
    #[param(id = 171, name = "Fret 2+ Any Octave", group = "Fret 2+", default = false)]
    pub half2_random: BoolParam,

    #[param(id = 142, name = "Fret 3+", group = "Fret 3+", default = false)]
    pub half3_on: BoolParam,
    #[param(id = 152, name = "Fret 3+ Channel", group = "Fret 3+", range = "discrete(1, 16)", default = 1)]
    pub half3_channel: IntParam,
    #[param(id = 162, name = "Fret 3+ Octave", group = "Fret 3+", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub half3_octave: IntParam,
    #[param(id = 172, name = "Fret 3+ Any Octave", group = "Fret 3+", default = false)]
    pub half3_random: BoolParam,

    #[param(id = 143, name = "Fret 4+", group = "Fret 4+", default = false)]
    pub half4_on: BoolParam,
    #[param(id = 153, name = "Fret 4+ Channel", group = "Fret 4+", range = "discrete(1, 16)", default = 1)]
    pub half4_channel: IntParam,
    #[param(id = 163, name = "Fret 4+ Octave", group = "Fret 4+", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub half4_octave: IntParam,
    #[param(id = 173, name = "Fret 4+ Any Octave", group = "Fret 4+", default = false)]
    pub half4_random: BoolParam,

    #[param(id = 144, name = "Fret 5+", group = "Fret 5+", default = false)]
    pub half5_on: BoolParam,
    #[param(id = 154, name = "Fret 5+ Channel", group = "Fret 5+", range = "discrete(1, 16)", default = 1)]
    pub half5_channel: IntParam,
    #[param(id = 164, name = "Fret 5+ Octave", group = "Fret 5+", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub half5_octave: IntParam,
    #[param(id = 174, name = "Fret 5+ Any Octave", group = "Fret 5+", default = false)]
    pub half5_random: BoolParam,

    #[param(id = 145, name = "Fret 6+", group = "Fret 6+", default = false)]
    pub half6_on: BoolParam,
    #[param(id = 155, name = "Fret 6+ Channel", group = "Fret 6+", range = "discrete(1, 16)", default = 1)]
    pub half6_channel: IntParam,
    #[param(id = 165, name = "Fret 6+ Octave", group = "Fret 6+", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub half6_octave: IntParam,
    #[param(id = 175, name = "Fret 6+ Any Octave", group = "Fret 6+", default = false)]
    pub half6_random: BoolParam,

    #[param(id = 146, name = "Fret 7+", group = "Fret 7+", default = false)]
    pub half7_on: BoolParam,
    #[param(id = 156, name = "Fret 7+ Channel", group = "Fret 7+", range = "discrete(1, 16)", default = 1)]
    pub half7_channel: IntParam,
    #[param(id = 166, name = "Fret 7+ Octave", group = "Fret 7+", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub half7_octave: IntParam,
    #[param(id = 176, name = "Fret 7+ Any Octave", group = "Fret 7+", default = false)]
    pub half7_random: BoolParam,

    #[param(id = 147, name = "Fret 8+", group = "Fret 8+", default = false)]
    pub half8_on: BoolParam,
    #[param(id = 157, name = "Fret 8+ Channel", group = "Fret 8+", range = "discrete(1, 16)", default = 1)]
    pub half8_channel: IntParam,
    #[param(id = 167, name = "Fret 8+ Octave", group = "Fret 8+", range = "discrete(-36, 36)", default = 0, unit = "st", format = "fmt_octave", parse = "parse_octave")]
    pub half8_octave: IntParam,
    #[param(id = 177, name = "Fret 8+ Any Octave", group = "Fret 8+", default = false)]
    pub half8_random: BoolParam,

    #[param(
        id = 100,
        name = "Gravity",
        group = "Rain",
        range = "log(10, 400)",
        default = 100.0,
        unit = "%",
        flags = "automatable | modulatable"
    )]
    pub gravity: FloatParam,
    #[param(
        id = 101,
        name = "Tilt",
        group = "Rain",
        range = "linear(-90, 90)",
        default = 0.0,
        flags = "automatable | modulatable",
        format = "fmt_degrees",
        parse = "parse_degrees"
    )]
    pub tilt: FloatParam,
    #[param(
        id = 102,
        name = "Wind",
        group = "Rain",
        range = "linear(0, 100)",
        default = 0.0,
        unit = "%",
        flags = "automatable | modulatable"
    )]
    pub wind: FloatParam,
    #[param(
        id = 103,
        name = "Bounce",
        group = "Rain",
        range = "linear(0, 100)",
        default = 60.0,
        unit = "%",
        flags = "automatable | modulatable"
    )]
    pub bounce: FloatParam,
    #[param(
        id = 104,
        name = "Quantize",
        group = "Rain",
        range = "linear(0, 100)",
        default = 100.0,
        unit = "%",
        flags = "automatable | modulatable"
    )]
    pub quantize: FloatParam,
    #[param(
        id = 105,
        name = "Note Grid",
        group = "Rain",
        range = "discrete(0, 7)",
        default = 7,
        format = "fmt_note_grid",
        parse = "parse_note_grid"
    )]
    pub note_grid: IntParam,
    #[param(id = 106, name = "Always New", group = "Rain", default = false)]
    pub fresh: BoolParam,
    #[param(id = 107, name = "Resonance", group = "Rain", range = "discrete(0, 3)", default = 0, format = "fmt_answer", parse = "parse_answer")]
    pub answer: IntParam,
    #[param(id = 108, name = "Resonance Time", group = "Rain", range = "discrete(0, 15)", default = 4, format = "fmt_answer_time", parse = "parse_answer_time")]
    pub answer_time: IntParam,
    #[param(id = 109, name = "Resonance Strength", group = "Rain", range = "linear(0, 100)", default = 70.0, unit = "%", flags = "automatable | modulatable")]
    pub answer_strength: FloatParam,

    /// Quantize, Note Grid and Always New count for the snow too.
    #[param(id = 110, name = "Snowfall", group = "Snow", range = "log(0.25, 8)", default = 2.0, flags = "automatable | modulatable", format = "fmt_flakes", parse = "parse_flakes")]
    pub snowfall: FloatParam,
    #[param(id = 111, name = "Flake Size", group = "Snow", range = "linear(0, 100)", default = 35.0, unit = "%", flags = "automatable | modulatable")]
    pub flake_size: FloatParam,
    #[param(id = 112, name = "Fall Speed", group = "Snow", range = "log(50, 400)", default = 100.0, unit = "%", flags = "automatable | modulatable")]
    pub fall_speed: FloatParam,
    #[param(id = 113, name = "Speed Spread", group = "Snow", range = "linear(0, 100)", default = 60.0, unit = "%", flags = "automatable | modulatable")]
    pub speed_spread: FloatParam,
    #[param(id = 114, name = "Flutter", group = "Snow", range = "linear(0, 100)", default = 50.0, unit = "%", flags = "automatable | modulatable")]
    pub flutter: FloatParam,
    #[param(id = 115, name = "Snow Wind", group = "Snow", range = "linear(-100, 100)", default = 25.0, unit = "%", flags = "automatable | modulatable")]
    pub snow_wind: FloatParam,
    #[param(id = 116, name = "Gusts", group = "Snow", range = "linear(0, 100)", default = 40.0, unit = "%", flags = "automatable | modulatable")]
    pub gusts: FloatParam,
    #[param(id = 117, name = "Muffle", group = "Snow", range = "linear(0, 100)", default = 60.0, unit = "%", flags = "automatable | modulatable")]
    pub muffle: FloatParam,
    #[param(id = 118, name = "Plough", group = "Snow", range = "discrete(0, 6)", default = 1, format = "fmt_plough", parse = "parse_plough")]
    pub plough: IntParam,
    #[param(id = 119, name = "Plough Time", group = "Snow", range = "discrete(0, 3)", default = 2, format = "fmt_plough_time", parse = "parse_plough_time")]
    pub plough_time: IntParam,
    #[param(id = 120, name = "Plough Plays", group = "Snow", default = true)]
    pub plough_plays: BoolParam,
    #[param(id = 121, name = "Snow Repeat", group = "Snow", range = "discrete(0, 4)", default = 0, format = "fmt_repeat", parse = "parse_repeat")]
    pub snow_repeat: IntParam,
    #[param(id = 122, name = "Snow Channel", group = "Snow", range = "discrete(1, 16)", default = 1)]
    pub snow_channel: IntParam,
    #[param(id = 123, name = "Plough Channel", group = "Snow", range = "discrete(1, 16)", default = 1)]
    pub plough_channel: IntParam,

    /// Always New counts for the Game of Life too.
    #[param(id = 124, name = "Life Plays", group = "Life", range = "discrete(0, 1)", default = 0, format = "fmt_way", parse = "parse_way")]
    pub life_way: IntParam,
    #[param(id = 125, name = "Life Step", group = "Life", range = "discrete(0, 6)", default = 4, format = "fmt_life_step", parse = "parse_life_step")]
    pub life_step: IntParam,
    #[param(id = 126, name = "Columns", group = "Life", range = "discrete(8, 32)", default = 16)]
    pub columns: IntParam,
    #[param(id = 127, name = "Rows", group = "Life", range = "discrete(8, 32)", default = 16)]
    pub rows: IntParam,
    #[param(id = 128, name = "Hold Generation", group = "Life", default = false)]
    pub hold: BoolParam,
    #[param(id = 129, name = "When It Dies", group = "Life", range = "discrete(0, 2)", default = 0, format = "fmt_end", parse = "parse_end")]
    pub life_end: IntParam,
    #[param(id = 130, name = "Life Repeat", group = "Life", range = "discrete(0, 6)", default = 0, format = "fmt_life_repeat", parse = "parse_life_repeat")]
    pub life_repeat: IntParam,
    #[param(id = 131, name = "Most Notes", group = "Life", range = "discrete(1, 16)", default = 8)]
    pub most_notes: IntParam,
    #[param(id = 132, name = "Fade With Age", group = "Life", range = "linear(0, 100)", default = 50.0, unit = "%", flags = "automatable | modulatable")]
    pub fade: FloatParam,
    #[param(id = 133, name = "Join Neighbours", group = "Life", default = false)]
    pub join: BoolParam,
    #[param(id = 134, name = "Life Channel", group = "Life", range = "discrete(1, 16)", default = 1)]
    pub life_channel: IntParam,

    /// Quantize, Note Grid and Always New count for the bowls too.
    #[param(id = 180, name = "Pools", group = "Bowls", range = "discrete(1, 5)", default = 1)]
    pub pools: IntParam,
    #[param(id = 181, name = "Pool 1 Bowls", group = "Bowls", range = "discrete(1, 24)", default = 10)]
    pub pool1_bowls: IntParam,
    #[param(id = 182, name = "Pool 2 Bowls", group = "Bowls", range = "discrete(1, 24)", default = 9)]
    pub pool2_bowls: IntParam,
    #[param(id = 183, name = "Pool 3 Bowls", group = "Bowls", range = "discrete(1, 24)", default = 8)]
    pub pool3_bowls: IntParam,
    #[param(id = 184, name = "Pool 4 Bowls", group = "Bowls", range = "discrete(1, 24)", default = 7)]
    pub pool4_bowls: IntParam,
    #[param(id = 185, name = "Pool 5 Bowls", group = "Bowls", range = "discrete(1, 24)", default = 6)]
    pub pool5_bowls: IntParam,
    #[param(id = 186, name = "Swirls", group = "Bowls", range = "discrete(1, 8)", default = 3)]
    pub swirls: IntParam,
    #[param(id = 187, name = "Current", group = "Bowls", range = "log(20, 400)", default = 100.0, unit = "%", flags = "automatable | modulatable")]
    pub current: FloatParam,
    #[param(id = 188, name = "Bowl Size", group = "Bowls", range = "linear(0, 100)", default = 45.0, unit = "%", flags = "automatable | modulatable")]
    pub bowl_size: FloatParam,
    #[param(id = 189, name = "Wander", group = "Bowls", range = "linear(0, 100)", default = 40.0, unit = "%", flags = "automatable | modulatable")]
    pub wander: FloatParam,
    #[param(id = 190, name = "Attraction", group = "Bowls", range = "linear(0, 100)", default = 15.0, unit = "%", flags = "automatable | modulatable")]
    pub attraction: FloatParam,
    #[param(id = 191, name = "Rebound", group = "Bowls", range = "linear(0, 100)", default = 60.0, unit = "%", flags = "automatable | modulatable")]
    pub rebound: FloatParam,
    #[param(id = 192, name = "Clink Plays", group = "Bowls", range = "discrete(0, 2)", default = 0, format = "fmt_rings", parse = "parse_rings")]
    pub clink: IntParam,
    #[param(id = 193, name = "Hard Rim", group = "Bowls", default = false)]
    pub rim: BoolParam,
    #[param(id = 194, name = "Sort Pools", group = "Bowls", default = false)]
    pub sorted: BoolParam,
    #[param(id = 195, name = "Pool 1 Channel", group = "Bowls", range = "discrete(1, 16)", default = 1)]
    pub pool1_channel: IntParam,
    #[param(id = 196, name = "Pool 2 Channel", group = "Bowls", range = "discrete(1, 16)", default = 1)]
    pub pool2_channel: IntParam,
    #[param(id = 197, name = "Pool 3 Channel", group = "Bowls", range = "discrete(1, 16)", default = 1)]
    pub pool3_channel: IntParam,
    #[param(id = 198, name = "Pool 4 Channel", group = "Bowls", range = "discrete(1, 16)", default = 1)]
    pub pool4_channel: IntParam,
    #[param(id = 199, name = "Pool 5 Channel", group = "Bowls", range = "discrete(1, 16)", default = 1)]
    pub pool5_channel: IntParam,
    #[param(id = 204, name = "Bowls Repeat", group = "Bowls", range = "discrete(0, 4)", default = 0, format = "fmt_repeat", parse = "parse_repeat")]
    pub bowls_repeat: IntParam,

    /// How many of each kind there are, and the channel each plays on. Quantize, Note Grid
    /// and Always New count for the shapes too.
    #[param(id = 210, name = "Circles", group = "Shapes", range = "discrete(0, 8)", default = 1)]
    pub circles: IntParam,
    #[param(id = 211, name = "Triangles", group = "Shapes", range = "discrete(0, 8)", default = 2)]
    pub triangles: IntParam,
    #[param(id = 212, name = "Squares", group = "Shapes", range = "discrete(0, 8)", default = 1)]
    pub squares: IntParam,
    #[param(id = 213, name = "Pentagons", group = "Shapes", range = "discrete(0, 8)", default = 1)]
    pub pentagons: IntParam,
    #[param(id = 214, name = "Hexagons", group = "Shapes", range = "discrete(0, 8)", default = 0)]
    pub hexagons: IntParam,
    #[param(id = 215, name = "Stars", group = "Shapes", range = "discrete(0, 8)", default = 0)]
    pub stars: IntParam,
    #[param(id = 216, name = "Circle Channel", group = "Shapes", range = "discrete(1, 16)", default = 1)]
    pub circle_channel: IntParam,
    #[param(id = 217, name = "Triangle Channel", group = "Shapes", range = "discrete(1, 16)", default = 1)]
    pub triangle_channel: IntParam,
    #[param(id = 218, name = "Square Channel", group = "Shapes", range = "discrete(1, 16)", default = 1)]
    pub square_channel: IntParam,
    #[param(id = 219, name = "Pentagon Channel", group = "Shapes", range = "discrete(1, 16)", default = 1)]
    pub pentagon_channel: IntParam,
    #[param(id = 220, name = "Hexagon Channel", group = "Shapes", range = "discrete(1, 16)", default = 1)]
    pub hexagon_channel: IntParam,
    #[param(id = 221, name = "Star Channel", group = "Shapes", range = "discrete(1, 16)", default = 1)]
    pub star_channel: IntParam,
    #[param(id = 222, name = "Shape Size", group = "Shapes", range = "linear(0, 100)", default = 45.0, unit = "%", flags = "automatable | modulatable")]
    pub shape_size: FloatParam,
    #[param(id = 223, name = "Shape Speed", group = "Shapes", range = "log(20, 400)", default = 100.0, unit = "%", flags = "automatable | modulatable")]
    pub shape_speed: FloatParam,
    #[param(id = 224, name = "Spin", group = "Shapes", range = "linear(0, 100)", default = 40.0, unit = "%", flags = "automatable | modulatable")]
    pub spin: FloatParam,
    #[param(id = 225, name = "Bend", group = "Shapes", range = "linear(0, 100)", default = 20.0, unit = "%", flags = "automatable | modulatable")]
    pub bend: FloatParam,
    /// Notes from one corner of a shape to the next.
    #[param(id = 226, name = "Corner Step", group = "Shapes", range = "discrete(-4, 4)", default = 2)]
    pub corner_step: IntParam,
    #[param(id = 227, name = "Hits Play", group = "Shapes", range = "discrete(0, 2)", default = 0, format = "fmt_hits", parse = "parse_hits")]
    pub hits: IntParam,
    #[param(id = 228, name = "Lines Play", group = "Shapes", range = "discrete(0, 2)", default = 1, format = "fmt_relay", parse = "parse_relay")]
    pub relay: IntParam,
    #[param(id = 229, name = "Line Speed", group = "Shapes", range = "log(20, 400)", default = 100.0, unit = "%", flags = "automatable | modulatable")]
    pub line_speed: FloatParam,
    #[param(id = 230, name = "Line Strength", group = "Shapes", range = "linear(0, 100)", default = 70.0, unit = "%", flags = "automatable | modulatable")]
    pub line_strength: FloatParam,
    #[param(id = 231, name = "Shapes Repeat", group = "Shapes", range = "discrete(0, 4)", default = 0, format = "fmt_repeat", parse = "parse_repeat")]
    pub shapes_repeat: IntParam,

    /// The wheels: how long one takes to get round the ring, how long its line stays, and
    /// what is in each of them. Quantize and Note Grid count for them too.
    #[param(id = 240, name = "Lap", group = "Wheels", range = "discrete(0, 11)", default = 3, format = "fmt_lap", parse = "parse_lap")]
    pub lap: IntParam,
    #[param(id = 241, name = "Ink Lasts", group = "Wheels", range = "discrete(0, 6)", default = 0, format = "fmt_last", parse = "parse_last")]
    pub ink_lasts: IntParam,
    #[param(id = 242, name = "Ink Notes", group = "Wheels", range = "discrete(0, 1)", default = 0, format = "fmt_ink_notes", parse = "parse_ink_notes")]
    pub ink_notes: IntParam,
    #[param(id = 250, name = "Pen 1", group = "Wheels", default = true)]
    pub pen1_on: BoolParam,
    #[param(id = 251, name = "Pen 1 Wheel", group = "Wheels", range = "discrete(0, 19)", default = 5, format = "fmt_teeth", parse = "parse_teeth")]
    pub pen1_wheel: IntParam,
    #[param(id = 252, name = "Pen 1 Distance", group = "Wheels", range = "linear(0, 100)", default = 85.0, unit = "%", flags = "automatable | modulatable")]
    pub pen1_distance: FloatParam,
    #[param(id = 253, name = "Pen 1 Angle", group = "Wheels", range = "linear(-180, 180)", default = 0.0, flags = "automatable | modulatable", format = "fmt_degrees", parse = "parse_degrees")]
    pub pen1_angle: FloatParam,
    #[param(id = 254, name = "Pen 1 Hoops", group = "Wheels", default = true)]
    pub pen1_hoops: BoolParam,
    #[param(id = 255, name = "Pen 1 Ink", group = "Wheels", range = "discrete(0, 2)", default = 0, format = "fmt_ink", parse = "parse_ink")]
    pub pen1_ink: IntParam,
    #[param(id = 256, name = "Pen 1 Octave", group = "Wheels", range = "discrete(-3, 3)", default = 0)]
    pub pen1_octave: IntParam,
    #[param(id = 257, name = "Pen 1 Channel", group = "Wheels", range = "discrete(1, 16)", default = 1)]
    pub pen1_channel: IntParam,
    #[param(id = 260, name = "Pen 2", group = "Wheels", default = false)]
    pub pen2_on: BoolParam,
    #[param(id = 261, name = "Pen 2 Wheel", group = "Wheels", range = "discrete(0, 19)", default = 6, format = "fmt_teeth", parse = "parse_teeth")]
    pub pen2_wheel: IntParam,
    #[param(id = 262, name = "Pen 2 Distance", group = "Wheels", range = "linear(0, 100)", default = 90.0, unit = "%", flags = "automatable | modulatable")]
    pub pen2_distance: FloatParam,
    #[param(id = 263, name = "Pen 2 Angle", group = "Wheels", range = "linear(-180, 180)", default = 0.0, flags = "automatable | modulatable", format = "fmt_degrees", parse = "parse_degrees")]
    pub pen2_angle: FloatParam,
    #[param(id = 264, name = "Pen 2 Hoops", group = "Wheels", default = true)]
    pub pen2_hoops: BoolParam,
    #[param(id = 265, name = "Pen 2 Ink", group = "Wheels", range = "discrete(0, 2)", default = 0, format = "fmt_ink", parse = "parse_ink")]
    pub pen2_ink: IntParam,
    #[param(id = 266, name = "Pen 2 Octave", group = "Wheels", range = "discrete(-3, 3)", default = 0)]
    pub pen2_octave: IntParam,
    #[param(id = 267, name = "Pen 2 Channel", group = "Wheels", range = "discrete(1, 16)", default = 1)]
    pub pen2_channel: IntParam,
    #[param(id = 270, name = "Pen 3", group = "Wheels", default = false)]
    pub pen3_on: BoolParam,
    #[param(id = 271, name = "Pen 3 Wheel", group = "Wheels", range = "discrete(0, 19)", default = 3, format = "fmt_teeth", parse = "parse_teeth")]
    pub pen3_wheel: IntParam,
    #[param(id = 272, name = "Pen 3 Distance", group = "Wheels", range = "linear(0, 100)", default = 90.0, unit = "%", flags = "automatable | modulatable")]
    pub pen3_distance: FloatParam,
    #[param(id = 273, name = "Pen 3 Angle", group = "Wheels", range = "linear(-180, 180)", default = 0.0, flags = "automatable | modulatable", format = "fmt_degrees", parse = "parse_degrees")]
    pub pen3_angle: FloatParam,
    #[param(id = 274, name = "Pen 3 Hoops", group = "Wheels", default = true)]
    pub pen3_hoops: BoolParam,
    #[param(id = 275, name = "Pen 3 Ink", group = "Wheels", range = "discrete(0, 2)", default = 0, format = "fmt_ink", parse = "parse_ink")]
    pub pen3_ink: IntParam,
    #[param(id = 276, name = "Pen 3 Octave", group = "Wheels", range = "discrete(-3, 3)", default = 0)]
    pub pen3_octave: IntParam,
    #[param(id = 277, name = "Pen 3 Channel", group = "Wheels", range = "discrete(1, 16)", default = 1)]
    pub pen3_channel: IntParam,
    #[param(id = 280, name = "Pen 4", group = "Wheels", default = false)]
    pub pen4_on: BoolParam,
    #[param(id = 281, name = "Pen 4 Wheel", group = "Wheels", range = "discrete(0, 19)", default = 10, format = "fmt_teeth", parse = "parse_teeth")]
    pub pen4_wheel: IntParam,
    #[param(id = 282, name = "Pen 4 Distance", group = "Wheels", range = "linear(0, 100)", default = 50.0, unit = "%", flags = "automatable | modulatable")]
    pub pen4_distance: FloatParam,
    #[param(id = 283, name = "Pen 4 Angle", group = "Wheels", range = "linear(-180, 180)", default = 0.0, flags = "automatable | modulatable", format = "fmt_degrees", parse = "parse_degrees")]
    pub pen4_angle: FloatParam,
    #[param(id = 284, name = "Pen 4 Hoops", group = "Wheels", default = true)]
    pub pen4_hoops: BoolParam,
    #[param(id = 285, name = "Pen 4 Ink", group = "Wheels", range = "discrete(0, 2)", default = 0, format = "fmt_ink", parse = "parse_ink")]
    pub pen4_ink: IntParam,
    #[param(id = 286, name = "Pen 4 Octave", group = "Wheels", range = "discrete(-3, 3)", default = 0)]
    pub pen4_octave: IntParam,
    #[param(id = 287, name = "Pen 4 Channel", group = "Wheels", range = "discrete(1, 16)", default = 1)]
    pub pen4_channel: IntParam,

    /// Which pattern plays, or shall play next.
    #[param(id = 200, name = "Pattern", group = "Patterns", range = "discrete(1, 16)", default = 1, format = "fmt_pattern", parse = "parse_pattern")]
    pub pattern: IntParam,
    #[param(id = 201, name = "Advance Patterns", group = "Patterns", default = false)]
    pub advance: BoolParam,
    #[param(id = 202, name = "Change Pattern", group = "Patterns", range = "discrete(0, 3)", default = 2, format = "fmt_when", parse = "parse_when")]
    pub when: IntParam,
    #[param(id = 203, name = "Start Over", group = "Patterns", default = false)]
    pub start_over: BoolParam,

    /// Goes up whenever something that is not a parameter changes (a pattern,
    /// the notes that are switched off, a look), because the host is told of
    /// no other change and would not offer to save the project.
    #[param(id = 90, name = "Edits", group = "Internal", range = "discrete(0, 1000000)", default = 0, flags = "hidden")]
    pub revision: IntParam,

    #[skip]
    pub shared: Arc<Shared>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let s = PluginParams::default().settings();
        assert_eq!((s.step, s.loop_beats, s.count, s.bars[0].active, s.bars[1].active), (1, 4.0, 24, true, false));
        assert_eq!((s.free, s.note_min, s.note_max, s.enabled), (0.0625, 36, 96, u128::MAX));
    }
}
