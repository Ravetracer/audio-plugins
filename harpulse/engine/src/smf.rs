//! A recording as a standard MIDI file.

use crate::seq::Event;

/// A note event at a time in quarter notes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timed {
    pub beat: f64,
    pub event: Event,
}

/// Ticks per quarter note.
const PPQ: f64 = 960.0;

fn var_len(out: &mut Vec<u8>, v: u32) {
    let mut started = false;
    for shift in [21, 14, 7, 0] {
        #[allow(clippy::cast_possible_truncation)]
        let b = ((v >> shift) & 0x7F) as u8;
        if shift == 0 {
            out.push(b);
        } else if started || b != 0 {
            started = true;
            out.push(b | 0x80);
        }
    }
}

/// A format 0 file with one track. Notes still open at `end` stop there.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn write(events: &[Timed], end: f64, tempo: f64) -> Vec<u8> {
    let tick = |b: f64| (b.max(0.0) * PPQ).round() as u32;
    // (tick, on, channel, key, velocity): an off sorts before an on.
    let mut list: Vec<(u32, bool, u8, u8, u8)> = events
        .iter()
        .map(|t| (tick(t.beat), t.event.velocity > 0, t.event.channel & 15, t.event.key & 127, t.event.velocity & 127))
        .collect();
    list.sort_by_key(|e| (e.0, e.1));

    let mut open = [[false; 128]; 16];
    let mut track = Vec::with_capacity(list.len() * 4 + 32);
    let us = (60_000_000.0 / tempo.clamp(4.0, 1000.0)).round() as u32;
    track.extend_from_slice(&[0, 0xFF, 0x51, 3]);
    track.extend_from_slice(&us.to_be_bytes()[1..]);

    let mut at = 0;
    let mut put = |track: &mut Vec<u8>, t: u32, on: bool, ch: u8, key: u8, vel: u8| {
        var_len(track, t.max(at) - at);
        at = t.max(at);
        track.extend_from_slice(&[if on { 0x90 } else { 0x80 } | ch, key, vel]);
    };
    for (t, on, ch, key, vel) in list {
        let o = &mut open[usize::from(ch)][usize::from(key)];
        // The off of a note from before the recording began.
        if !on && !*o {
            continue;
        }
        *o = on;
        put(&mut track, t, on, ch, key, vel);
    }
    for (ch, keys) in open.iter().enumerate() {
        for (key, o) in keys.iter().enumerate() {
            if *o {
                put(&mut track, tick(end), false, ch as u8, key as u8, 0);
            }
        }
    }
    var_len(&mut track, tick(end).max(at) - at);
    track.extend_from_slice(&[0xFF, 0x2F, 0]);

    let mut out = Vec::with_capacity(track.len() + 22);
    out.extend_from_slice(b"MThd\0\0\0\x06\0\0\0\x01");
    out.extend_from_slice(&(PPQ as u16).to_be_bytes());
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(track.len() as u32).to_be_bytes());
    out.extend_from_slice(&track);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(beat: f64, key: u8, velocity: u8) -> Timed {
        Timed { beat, event: Event { frame: 0, channel: 1, key, velocity } }
    }

    #[test]
    fn bytes() {
        let f = write(&[ev(0.0, 60, 100), ev(1.0, 60, 0), ev(1.0, 60, 90), ev(0.5, 40, 0)], 2.0, 120.0);
        let body = [
            0, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20, // 500000 us
            0, 0x91, 60, 100, //
            0x87, 0x40, 0x81, 60, 0, // 960 ticks later, off before on
            0, 0x91, 60, 90, //
            0x87, 0x40, 0x81, 60, 0, // still open at the end
            0, 0xFF, 0x2F, 0,
        ];
        assert_eq!(&f[..14], b"MThd\0\0\0\x06\0\0\0\x01\x03\xC0");
        assert_eq!(&f[14..22], [b'M', b'T', b'r', b'k', 0, 0, 0, body.len() as u8]);
        assert_eq!(&f[22..], body);
    }

    #[test]
    fn long_deltas() {
        let mut v = Vec::new();
        for n in [0, 127, 128, 16383, 16384, 0x0FFF_FFFF] {
            var_len(&mut v, n);
        }
        assert_eq!(v, [0, 0x7F, 0x81, 0, 0xFF, 0x7F, 0x81, 0x80, 0, 0xFF, 0xFF, 0xFF, 0x7F]);
    }
}
