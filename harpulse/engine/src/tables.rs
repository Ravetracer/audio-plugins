//! The lists the parameters choose from.
//!
//! **Append only.** A host stores a choice as its position in the list, so an
//! entry that moves changes what saved projects play.

/// A note collection: intervals above the lowest note, and how far the next
/// round of them is moved up.
pub struct Collection {
    pub name: &'static str,
    pub steps: &'static [i16],
    pub span: i16,
}

const fn c(name: &'static str, steps: &'static [i16]) -> Collection {
    Collection { name, steps, span: 12 }
}
const fn w(name: &'static str, steps: &'static [i16], span: i16) -> Collection {
    Collection { name, steps, span }
}

pub const COLLECTIONS: &[Collection] = &[
    // Pentatonics and other open sets.
    c("Minor Pentatonic", &[0, 3, 5, 7, 10]),
    c("Major Pentatonic", &[0, 2, 4, 7, 9]),
    c("Suspended Pentatonic", &[0, 2, 5, 7, 10]),
    c("Hirajoshi", &[0, 2, 3, 7, 8]),
    c("Insen", &[0, 1, 5, 7, 10]),
    c("Iwato", &[0, 1, 5, 6, 10]),
    c("Kumoi", &[0, 2, 3, 7, 9]),
    c("Pelog", &[0, 1, 3, 7, 8]),
    // Triads.
    c("Major", &[0, 4, 7]),
    c("Minor", &[0, 3, 7]),
    c("Diminished", &[0, 3, 6]),
    c("Augmented", &[0, 4, 8]),
    c("Sus 2", &[0, 2, 7]),
    c("Sus 4", &[0, 5, 7]),
    c("Lydian Triad", &[0, 6, 7]),
    c("Phrygian Triad", &[0, 1, 7]),
    // Sixths and sevenths.
    c("Major 6", &[0, 4, 7, 9]),
    c("Minor 6", &[0, 3, 7, 9]),
    c("Major 7", &[0, 4, 7, 11]),
    c("Minor 7", &[0, 3, 7, 10]),
    c("Dominant 7", &[0, 4, 7, 10]),
    c("Minor Major 7", &[0, 3, 7, 11]),
    c("Half Diminished", &[0, 3, 6, 10]),
    c("Diminished 7", &[0, 3, 6, 9]),
    c("Major 7 #5", &[0, 4, 8, 11]),
    c("Minor 7 #5", &[0, 3, 8, 10]),
    c("Dominant 7 Sus 4", &[0, 5, 7, 10]),
    c("Major 7 #11", &[0, 4, 6, 7, 11]),
    // Ninths and wider, each round overlapping the next.
    c("Add 9", &[0, 4, 7, 14]),
    c("Minor Add 9", &[0, 3, 7, 14]),
    c("Major 9", &[0, 4, 7, 11, 14]),
    c("Minor 9", &[0, 3, 7, 10, 14]),
    c("Dominant 9", &[0, 4, 7, 10, 14]),
    c("6/9", &[0, 4, 7, 9, 14]),
    c("Minor 11", &[0, 3, 7, 10, 14, 17]),
    c("Major 9 #11", &[0, 4, 7, 11, 14, 18]),
    c("Dominant 13", &[0, 4, 7, 10, 14, 21]),
    // Scales.
    c("Major Scale", &[0, 2, 4, 5, 7, 9, 11]),
    c("Minor Scale", &[0, 2, 3, 5, 7, 8, 10]),
    c("Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    c("Phrygian", &[0, 1, 3, 5, 7, 8, 10]),
    c("Lydian", &[0, 2, 4, 6, 7, 9, 11]),
    c("Mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    c("Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]),
    c("Melodic Minor", &[0, 2, 3, 5, 7, 9, 11]),
    c("Whole Tone", &[0, 2, 4, 6, 8, 10]),
    c("Chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    // One interval, stacked.
    c("Octaves", &[0]),
    c("Fifth and Octave", &[0, 7]),
    c("Fourth and Octave", &[0, 5]),
    w("Minor Thirds", &[0], 3),
    w("Major Thirds", &[0], 4),
    w("Fourths", &[0], 5),
    w("Tritones", &[0], 6),
    w("Fifths", &[0], 7),
    w("Minor Sevenths", &[0], 10),
    // Wide and odd ones.
    w("Open Major", &[0, 7, 16], 24),
    w("Open Minor", &[0, 7, 15], 24),
    w("Open Major 9", &[0, 7, 14, 16, 23], 24),
    w("Open Minor 9", &[0, 7, 14, 15, 22], 24),
    w("Harmonics", &[0, 12, 19, 24, 28, 31, 34, 36], 48),
    w("Quartal", &[0, 5, 10, 15, 19], 24),
    w("Two Keys", &[0, 4, 7, 14, 18, 21], 24),
    w("Falling Fourths", &[7, 2, 9, 4, 11], 12),
];

/// A scale as a set of the twelve steps above its root, bit 0 the root.
pub struct Scale {
    pub name: &'static str,
    pub mask: u16,
}

const fn s(name: &'static str, steps: &[u8]) -> Scale {
    let mut mask = 0u16;
    let mut i = 0;
    while i < steps.len() {
        mask |= 1 << steps[i];
        i += 1;
    }
    Scale { name, mask }
}

/// The entry whose steps come from the scale keyboard instead of the table.
pub const SCALE_CUSTOM: usize = 1;

pub const SCALES: &[Scale] = &[
    s("Chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    s("Custom", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    s("Major", &[0, 2, 4, 5, 7, 9, 11]),
    s("Minor", &[0, 2, 3, 5, 7, 8, 10]),
    s("Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]),
    s("Melodic Minor", &[0, 2, 3, 5, 7, 9, 11]),
    s("Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    s("Phrygian", &[0, 1, 3, 5, 7, 8, 10]),
    s("Lydian", &[0, 2, 4, 6, 7, 9, 11]),
    s("Mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    s("Locrian", &[0, 1, 3, 5, 6, 8, 10]),
    s("Major Pentatonic", &[0, 2, 4, 7, 9]),
    s("Minor Pentatonic", &[0, 3, 5, 7, 10]),
    s("Major Blues", &[0, 2, 3, 4, 7, 9]),
    s("Minor Blues", &[0, 3, 5, 6, 7, 10]),
    s("Major Triad", &[0, 4, 7]),
    s("Minor Triad", &[0, 3, 7]),
    s("Major 7 Chord", &[0, 4, 7, 11]),
    s("Minor 7 Chord", &[0, 3, 7, 10]),
    s("Dominant 7 Chord", &[0, 4, 7, 10]),
    s("Whole Tone", &[0, 2, 4, 6, 8, 10]),
    s("Diminished", &[0, 2, 3, 5, 6, 8, 9, 11]),
    s("Dominant Diminished", &[0, 1, 3, 4, 6, 7, 9, 10]),
    s("Augmented", &[0, 3, 4, 7, 8, 11]),
    s("Harmonic Major", &[0, 2, 4, 5, 7, 8, 11]),
    s("Double Harmonic", &[0, 1, 4, 5, 7, 8, 11]),
    s("Hungarian Minor", &[0, 2, 3, 6, 7, 8, 11]),
    s("Hungarian Major", &[0, 3, 4, 6, 7, 9, 10]),
    s("Romanian Minor", &[0, 2, 3, 6, 7, 9, 10]),
    s("Neapolitan Minor", &[0, 1, 3, 5, 7, 8, 11]),
    s("Neapolitan Major", &[0, 1, 3, 5, 7, 9, 11]),
    s("Phrygian Dominant", &[0, 1, 4, 5, 7, 8, 10]),
    s("Lydian Dominant", &[0, 2, 4, 6, 7, 9, 10]),
    s("Lydian Augmented", &[0, 2, 4, 6, 8, 9, 11]),
    s("Lydian Diminished", &[0, 2, 3, 6, 7, 9, 11]),
    s("Altered", &[0, 1, 3, 4, 6, 8, 10]),
    s("Half Diminished", &[0, 2, 3, 5, 6, 8, 10]),
    s("Aeolian Dominant", &[0, 2, 4, 5, 7, 8, 10]),
    s("Dorian b2", &[0, 1, 3, 5, 7, 9, 10]),
    s("Major Locrian", &[0, 2, 4, 5, 6, 8, 10]),
    s("Persian", &[0, 1, 4, 5, 6, 8, 11]),
    s("Enigmatic", &[0, 1, 4, 6, 8, 10, 11]),
    s("Prometheus", &[0, 2, 4, 6, 9, 10]),
    s("Tritone", &[0, 1, 4, 6, 7, 10]),
    s("Spanish", &[0, 1, 3, 4, 5, 7, 8, 10]),
    s("Bebop Major", &[0, 2, 4, 5, 7, 8, 9, 11]),
    s("Bebop Dominant", &[0, 2, 4, 5, 7, 9, 10, 11]),
    s("Bebop Dorian", &[0, 2, 3, 4, 5, 7, 9, 10]),
    s("Hirajoshi", &[0, 2, 3, 7, 8]),
    s("Insen", &[0, 1, 5, 7, 10]),
    s("Iwato", &[0, 1, 5, 6, 10]),
    s("Kumoi", &[0, 2, 3, 7, 9]),
    s("Yo", &[0, 2, 5, 7, 9]),
    s("Pelog", &[0, 1, 3, 7, 8]),
    s("Egyptian", &[0, 2, 5, 7, 10]),
    s("Balinese", &[0, 1, 3, 6, 7, 8, 10]),
    s("Fifths", &[0, 7]),
    s("Fourths", &[0, 5]),
    s("Root Only", &[0]),
    s("Raga Todi", &[0, 1, 3, 6, 7, 8, 11]),
    s("Raga Marwa", &[0, 1, 4, 6, 7, 9, 11]),
];

pub const NOTE_NAMES: [&str; 12] =
    ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// Quantized offset: each note sits one n-th of a turn behind the last.
pub const STEPS: &[u16] =
    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 21, 24, 28, 32, 36, 40, 48, 64, 96, 128];

/// Loop length in quarter notes.
pub const LOOPS: &[f64] = &[
    0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0,
    15.0, 16.0, 20.0, 24.0, 28.0, 32.0, 40.0, 48.0, 64.0, 96.0, 128.0,
];

/// Grid divisions of a turn.
pub const GRIDS: &[u16] = &[2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 16, 18, 20, 24, 28, 32, 36, 40, 48, 64, 96, 128];

/// Note length as a part of the loop: numerator, denominator.
pub const LENGTHS: &[(u16, u16)] = &[
    (1, 128), (1, 96), (1, 64), (1, 48), (1, 32), (1, 24), (1, 16), (1, 12), (1, 10), (1, 8),
    (1, 6), (1, 5), (1, 4), (1, 3), (3, 8), (1, 2), (5, 8), (2, 3), (3, 4), (7, 8), (1, 1),
];

/// Grids notes can be moved to, as parts of a whole note; 0 goes by the taps.
pub const NOTE_GRIDS: &[u16] = &[4, 6, 8, 12, 16, 24, 32, 0];

/// Times after which a string answers another, as parts of a whole note.
pub const ANSWERS: &[(u16, u16)] = &[
    (1, 64), (1, 32), (1, 24), (3, 64), (1, 16), (1, 12), (3, 32), (1, 8),
    (1, 6), (3, 16), (1, 4), (1, 3), (3, 8), (1, 2), (3, 4), (1, 1),
];

/// When the snow plough comes: never, by chance, or every so many beats.
pub const PLOUGHS: &[u16] = &[0, 1, 8, 16, 32, 64, 128];
/// Beats it takes across.
pub const PLOUGH_TIMES: &[u16] = &[1, 2, 4, 8];
/// Beats after which the same snow falls again; 0 is never.
pub const REPEATS: &[u16] = &[0, 4, 8, 16, 32];

/// Steps on the board of the Game of Life, as parts of a whole note.
pub const LIFE_STEPS: &[u16] = &[4, 6, 8, 12, 16, 24, 32];
/// Generations after which the painting comes back; 0 is never.
pub const LIFE_REPEATS: &[u16] = &[0, 2, 4, 8, 16, 32, 64];

/// Beats a wheel takes to get round the ring.
pub const LAPS: &[u16] = &[1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 24, 32];
/// Laps a line of a wheel's pen stays; 0 is until its figure closes.
pub const LASTS: &[u16] = &[0, 1, 2, 3, 4, 6, 8];

/// Octave shifts of a trigger bar, in semitones.
pub const OCTAVES: &[i16] = &[-36, -24, -12, 0, 12, 24, 36];

/// "C3" for 60, the convention most hosts use for a piano roll.
#[must_use]
pub fn note_name(key: u8) -> String {
    format!("{}{}", NOTE_NAMES[usize::from(key % 12)], i16::from(key / 12) - 2)
}

/// Reads "C3", "f#2", "Bb1" or a plain key number.
#[must_use]
pub fn parse_note(text: &str) -> Option<u8> {
    let t = text.trim();
    if let Ok(n) = t.parse::<i32>() {
        return u8::try_from(n).ok().filter(|n| *n < 128);
    }
    let mut it = t.chars();
    let base = match it.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = it.as_str();
    let (acc, rest) = match rest.chars().next() {
        Some('#') => (1, &rest[1..]),
        Some('b') => (-1, &rest[1..]),
        _ => (0, rest),
    };
    let octave: i32 = rest.trim().parse().ok()?;
    let key = (octave.checked_add(2)?).checked_mul(12)?.checked_add(base + acc)?;
    u8::try_from(key).ok().filter(|n| *n < 128)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for k in 0..128u8 {
            assert_eq!(parse_note(&note_name(k)), Some(k));
        }
        assert_eq!(note_name(60), "C3");
        assert_eq!(parse_note("Bb2"), Some(58));
        assert_eq!(parse_note("H2"), None);
        assert_eq!(parse_note("C99999999999"), None);
    }

    #[test]
    fn lists_are_sane() {
        for l in [COLLECTIONS.iter().map(|c| c.name).collect::<Vec<_>>(), SCALES.iter().map(|s| s.name).collect()] {
            let mut d = l.clone();
            d.sort_unstable();
            d.dedup();
            assert_eq!(d.len(), l.len(), "duplicate name");
        }
        for c in COLLECTIONS {
            assert!(!c.steps.is_empty() && c.span > 0, "{}", c.name);
        }
        for s in SCALES {
            assert!(s.mask & 1 == 1, "{} lacks its root", s.name);
        }
        assert_eq!(SCALES[SCALE_CUSTOM].name, "Custom");
        assert!(LOOPS.windows(2).all(|w| w[0] < w[1]));
        assert!(STEPS.windows(2).all(|w| w[0] < w[1]));
    }
}
