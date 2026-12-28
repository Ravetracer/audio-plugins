//! Which pitches the notes of a sequence get.

use crate::MAX_NOTES;
use crate::tables::COLLECTIONS;

/// Everything the pitches depend on; they are only worked out again when it
/// changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PitchKey {
    /// Lowest and highest key of the range.
    pub lo: u8,
    pub hi: u8,
    pub collection: usize,
    /// Scale root, 0..12, and the steps above it that may sound.
    pub root: u8,
    pub mask: u16,
    /// Held keys to use instead of the collection, as bits; 0 for none.
    pub held: u128,
}

#[derive(Clone, Copy, Debug)]
pub struct Pitches {
    pub key: [u8; MAX_NOTES],
    /// The scale lets nothing through at all.
    pub silent: bool,
}

fn in_scale(k: &PitchKey, key: i16) -> bool {
    let step = (key - i16::from(k.root)).rem_euclid(12);
    k.mask & (1 << step) != 0
}

/// The nearest key of the scale, the lower one of two equally near.
fn snap(k: &PitchKey, key: i16) -> i16 {
    for d in 0..12 {
        if in_scale(k, key - d) {
            return key - d;
        }
        if in_scale(k, key + d) {
            return key + d;
        }
    }
    key
}

/// The pitch of every note, the innermost first.
///
/// The collection is laid out from the lowest key upwards, round after round,
/// until the highest key; the scale then removes what it does not contain,
/// and the notes walk through what is left, starting over at the top. If the
/// scale and the collection have nothing in common, the collection is moved
/// to the nearest keys of the scale instead of falling silent.
#[must_use]
pub fn pitches(k: &PitchKey) -> Pitches {
    let mut out = Pitches { key: [k.lo; MAX_NOTES], silent: k.mask & 0xFFF == 0 };
    if out.silent {
        return out;
    }
    let (lo, hi) = (i16::from(k.lo), i16::from(k.hi.max(k.lo)));

    let mut held = [0i16; 128];
    let (base, steps, span) = if k.held == 0 {
        let c = &COLLECTIONS[k.collection.min(COLLECTIONS.len() - 1)];
        (lo, c.steps, c.span)
    } else {
        let mut n = 0;
        #[allow(clippy::cast_possible_truncation)]
        let first = k.held.trailing_zeros() as i16;
        let mut last = first;
        for key in first..128 {
            if k.held & (1 << key) != 0 {
                held[n] = key - first;
                last = key;
                n += 1;
            }
        }
        // The chord plays where it is held if that is inside the range.
        let mut base = first;
        while base < lo {
            base += 12;
        }
        while base > hi && base - 12 >= lo {
            base -= 12;
        }
        (base, &held[..n], ((last - first) / 12 + 1) * 12)
    };

    let mut pool = [0u8; 256];
    let mut n = 0;
    for filter in [true, false] {
        let mut round = 0;
        while base + round <= hi && n < pool.len() {
            for s in steps {
                let mut key = base + round + s;
                if !(lo..=hi).contains(&key) {
                    continue;
                }
                if filter {
                    if !in_scale(k, key) {
                        continue;
                    }
                } else {
                    key = snap(k, key);
                    if !(lo..=hi).contains(&key) {
                        continue;
                    }
                }
                if n < pool.len() && (0..128).contains(&key) {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    {
                        pool[n] = key as u8;
                    }
                    n += 1;
                }
            }
            round += span;
        }
        if n > 0 {
            break;
        }
    }
    if n == 0 {
        // A range too narrow for any step of the collection.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            pool[0] = snap(k, lo).clamp(0, 127) as u8;
        }
        n = 1;
    }
    for (i, o) in out.key.iter_mut().enumerate() {
        *o = pool[i % n];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::SCALES;

    fn key(name: &str) -> PitchKey {
        PitchKey {
            lo: 60,
            hi: 84,
            collection: COLLECTIONS.iter().position(|c| c.name == name).unwrap(),
            root: 0,
            mask: 0xFFF,
            held: 0,
        }
    }

    #[test]
    fn climbs_and_starts_over() {
        let p = pitches(&key("Major"));
        assert_eq!(&p.key[..9], &[60, 64, 67, 72, 76, 79, 84, 60, 64]);
    }

    #[test]
    fn rounds_overlap_for_wide_chords() {
        let p = pitches(&key("Major 9"));
        assert_eq!(&p.key[..7], &[60, 64, 67, 71, 74, 72, 76]);
    }

    #[test]
    fn scale_filters() {
        let mut k = key("Chromatic");
        k.mask = SCALES.iter().find(|s| s.name == "Major").unwrap().mask;
        assert_eq!(&pitches(&k).key[..8], &[60, 62, 64, 65, 67, 69, 71, 72]);
        k.root = 2; // D major
        assert_eq!(&pitches(&k).key[..4], &[61, 62, 64, 66]);
    }

    #[test]
    fn nothing_in_common_snaps() {
        let mut k = key("Octaves");
        k.root = 1;
        k.mask = 1; // only C#
        assert_eq!(&pitches(&k).key[..3], &[61, 73, 61]);
        k.mask = 0;
        assert!(pitches(&k).silent);
    }

    #[test]
    fn held_notes_replace_the_collection() {
        let mut k = key("Major");
        k.held = (1 << 62) | (1 << 65) | (1 << 69);
        assert_eq!(&pitches(&k).key[..7], &[62, 65, 69, 74, 77, 81, 62]);
        // Held below the range: moved up into it.
        k.held = (1 << 38) | (1 << 45);
        assert_eq!(&pitches(&k).key[..3], &[62, 69, 74]);
    }

    #[test]
    fn everything_stays_in_scale_and_range() {
        for c in 0..COLLECTIONS.len() {
            for s in SCALES {
                for root in 0..12 {
                    let k = PitchKey { lo: 40, hi: 88, collection: c, root, mask: s.mask, held: 0 };
                    for p in pitches(&k).key {
                        assert!(in_scale(&k, i16::from(p)), "{} {} {root}", COLLECTIONS[c].name, s.name);
                        assert!((40..=88).contains(&p));
                    }
                }
            }
        }
    }

    #[test]
    fn extreme_ranges_do_not_panic() {
        for (lo, hi) in [(0, 127), (127, 127), (0, 0), (127, 0), (120, 127)] {
            for c in 0..COLLECTIONS.len() {
                for held in [0u128, 1, 1 << 127, u128::MAX] {
                    let k = PitchKey { lo, hi, collection: c, root: 3, mask: 0b1000, held };
                    assert!(pitches(&k).key.iter().all(|k| *k < 128));
                }
            }
        }
    }
}
