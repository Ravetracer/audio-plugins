//! What this plugin is called and how it looks.

use harpulse_engine::life::Board;
use harpulse_engine::shapes::{Sketch, Zone};
use harpulse_engine::rain::{Layout, Line, Tap};
use harpulse_engine::seq::Mode;
use harpulse_engine::wheels::{Hoop, Hoops};

use crate::params::id;
use crate::shared::{Look, look};

pub const NAME: &str = "Harpulse";
/// Marks its files and is their extension.
pub const KEY: &str = "harpulse";
pub const LOOK_EXT: &str = "harpulselook";
pub const LOOK_MARK: &str = "harpulse-look";
pub const ID: &str = "de.ravetracer.harpulse";
/// The size everything is laid out for.
pub const DESIGN: (u32, u32) = (1280, 800);

/// The looks that come with the plugin; the first is the default. Background,
/// wood, and the strings of the root and the fifth: red and blue, as on a
/// concert harp.
pub const LOOKS: &[(&str, Look)] = &[
    ("Sage", look(0xC7_D5CD, 0x13_2F2B, 0xC2_301F, 0x25_499C)),
    ("Sage at Night", look(0x0F_1F1C, 0xD3_E0D8, 0xF0_705C, 0x7F_A6F5)),
    ("Frost", look(0xE4_EAF1, 0x1D_2A44, 0xD0_2F67, 0x1D_7F92)),
    ("Night Concert", look(0x15_1C2B, 0xD8_DEE6, 0xF0_6A55, 0x6F_A8F5)),
    ("Blossom", look(0xF3_E3E1, 0x3A_1B2B, 0xB8_255F, 0x2F_6B8A)),
    ("Rosewood", look(0x2C_1518, 0xEC_D9CB, 0xFF_9166, 0xE2_BC55)),
    ("Spruce", look(0xE3_CFA6, 0x38_2014, 0xB0_2A1C, 0x1F_5673)),
    ("Moss", look(0x24_3023, 0xDD_E3CC, 0xF2_A33C, 0x86_CFC0)),
    ("Terracotta", look(0xF0_D9C8, 0x4A_2216, 0xC2_452D, 0x2C_6E6B)),
    ("Lagoon", look(0x0E_2230, 0xE2_EEF0, 0xFF_B454, 0x5A_D1C4)),
    ("Lavender", look(0xDD_D8EA, 0x2A_2145, 0xC0_3A5B, 0x4B_50C4)),
    ("Candlelight", look(0x17_130D, 0xE8_DCC0, 0xE3_B341, 0xD0_704E)),
];

/// The modes, in the order of `harpulse_engine::seq::Mode`, and the ways the
/// rain is drawn. In lower case they are what presets and projects say.
pub const MODES: [&str; 7] = ["Harp", "Rain", "Snow", "Life", "Bowls", "Shapes", "Wheels"];
pub const STYLES: [&str; 2] = ["Strings", "Bars"];

/// What the big dice rolls until told otherwise.
pub const RANDOMIZE: &[u32] = &[
    id::COLLECTION, id::FREE, id::EVEN, id::COUNT, id::LOOP, id::BOUNCE, id::FLAKE_SIZE, id::GUSTS, id::SWIRLS, id::BOWL_SIZE,
    id::SHAPE_SIZE, id::SPIN, id::PEN_WHEEL, id::PEN_DISTANCE, id::PEN_WHEEL + 10, id::PEN_DISTANCE + 10,
];

/// Whether a parameter has a say in a mode; the dice leave out the others.
pub fn plays(mode: Mode, id: u32) -> bool {
    let harp = matches!(
        id,
        id::FREE
            | id::EVEN
            | id::SPEED
            | id::GLOBAL
            | id::STEP
            | id::GRID_ON
            | id::GRID
            | id::COUNT
            | id::LOOP
            | id::INVERT
    ) || (id::SIXTEEN..id::REVISION).contains(&id)
        || (140..180).contains(&id);
    // Quantize, Note Grid and Always New belong to several.
    let sky = (id::QUANTIZE..=id::FRESH).contains(&id);
    let rain = (id::GRAVITY..=id::ANSWER_STRENGTH).contains(&id) && !sky;
    let snow = (id::SNOWFALL..=id::PLOUGH_CHANNEL).contains(&id);
    let life = (id::LIFE_WAY..=id::LIFE_CHANNEL).contains(&id);
    let bowls = (id::POOLS..=id::LAST_CHANNEL).contains(&id) || id == id::BOWLS_REPEAT;
    let shapes = (id::CIRCLES..=id::SHAPES_REPEAT).contains(&id);
    if (id::LAP..=id::LAST_PEN).contains(&id) || mode == Mode::Wheels {
        // They turn the same way every time.
        let theirs = !harp && !rain && !snow && !life && !bowls && !shapes && id != id::FRESH;
        return mode == Mode::Wheels && theirs;
    }
    if shapes || mode == Mode::Shapes {
        return mode == Mode::Shapes && !harp && !rain && !snow && !life && !bowls;
    }
    match mode {
        Mode::Rings => !sky && !rain && !snow && !life && !bowls,
        Mode::Rain => !harp && !snow && !life && !bowls,
        Mode::Snow => !harp && !rain && !life && !bowls,
        Mode::Bowls | Mode::Shapes | Mode::Wheels => !harp && !rain && !snow && !life,
        // Its rows go up from the lowest note as far as they go.
        Mode::Life => !harp && !rain && !snow && !bowls && !matches!(id, id::QUANTIZE | id::NOTE_GRID | id::NOTE_MAX),
    }
}

/// What is there when it rains for the first time.
pub fn first_rain() -> Layout {
    let tap = |x, drops, beats| Tap { x, drops, beats, ..Tap::default() };
    let line = |x, y, length, angle| Line { x, y, length, angle, ..Line::default() };
    Layout::new(
        &[tap(0.27, 1, 1), tap(0.7, 2, 3)],
        &[
            line(0.24, 0.2, 0.17, 14.0),
            line(0.72, 0.27, 0.12, -18.0),
            line(0.45, 0.35, 0.09, -12.0),
            line(0.53, 0.46, 0.2, 16.0),
            line(0.26, 0.49, 0.24, 10.0),
            line(0.8, 0.52, 0.14, -22.0),
            line(0.62, 0.65, 0.3, -6.0),
            line(0.4, 0.68, 0.07, 20.0),
        ],
    )
}

/// What is there when the shapes come out for the first time: a band for them to cross, and
/// a triangle, the square and the pentagon in a row.
pub fn first_sketch() -> Sketch {
    Sketch::new(&[Zone { p: [0.42, 0.0], size: [0.36, 1.0], ..Zone::default() }], &[[8, 16], [16, 24]])
}

/// What hangs in the ring when the wheels turn for the first time.
pub fn first_hoops() -> Hoops {
    let hoop = |x, y, r, span| Hoop { p: [x, y], size: [r; 2], span, ..Hoop::default() };
    Hoops::new(&[hoop(-0.3, 0.34, 0.42, 4), hoop(0.45, -0.2, 0.26, 4), hoop(0.1, -0.62, 0.15, 2)])
}

/// What is on the board before anything is painted on it.
pub fn first_board() -> Board {
    let lines = [
        "................", "................", "..........##....", ".........##.....", "..........#.....", "................",
        "................", "....#...........", "..#.#...........", "...##...........", "................", "................",
        "............###.", "................", "..###...........", "................",
    ];
    Board::read(lines.into_iter())
}

pub const COLOURS: [&str; 4] = ["Background", "Wood and beads", "Root strings", "Fifth strings"];
/// Said when a tool for notes is used with none selected; without it, such a
/// tool then takes all of them.
pub const NOTHING_SELECTED: Option<&str> = None;

/// The keys of the keyboard that can be shown.
pub const KEYS: std::ops::RangeInclusive<u8> = 36..=95;
