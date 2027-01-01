# Tunoize — design

## The idea

A radio is a mask. Turning the dial moves along a line; at some places the
music is heard, at others something else is. So the track is the picture, the
stations are white paint on a black mask, and the needle says which column of it
is being looked at.

- `dsp/dial.*`: the mask (`receptionAt`) and the **ether**, 28 emitters per band
  (6 Morse, 7 data, 9 whistles, 6 buzzes) placed by a seed. The window draws the
  same functions the engine plays, so what is seen is what is heard.
- `dsp/engine.*`: a 32-sample control tick moves the needle (Tune, scan,
  flywheel); then the band's receiver:
  - **AM, SW**: envelope detector, a heterodyne beside each carrier, AGC that
    lets the noise swell back after a strong station; a selective-fading comb.
  - **FM**: hiss that a station quiets, threshold clicks, distortion off tune.
  - **Digital**: 24 ms frames that are clean, muted, repeated or garbled.
- Mix 0 is the input bit for bit. There is no latency.
- `gui/Editor.*`: one class, because it is one picture. Cabinet and printed
  scales are cached; the needle, eye, mask and knobs are painted over them.
  X11, win32 and Cocoa backends are copies of Aurum's.

Parameter ids are fixed from the first release on. Presets store enum names:
append, never reorder.

## What it was measured against

Recordings of real receivers in `_dev/` (gitignored, not ours to share, never
sampled from):

| | found |
|---|---|
| AM noise | flat to 3 kHz, -4 dB at 4 k, -13 at 6 k, -20 at 8 k |
| SW static | strongest at 250-500 Hz, then about 5 dB per octave down |
| FM hiss | softly tilted: 5 dB from 60 Hz to 5 kHz, 10 dB to 12 kHz; drops 20 dB on a station |
| data stream | 50 baud FSK, 550 and 750 Hz |
| buzz | combs at exactly 50, 100 and 120 Hz |
| AGC | the noise needs about 2 s to come back after a strong station |
| whistles | glide through about 700 to 2000 Hz |

With levels aligned, Static is within 3 dB of the recordings from 250 Hz to
4 kHz on AM and FM, and within 4 dB on SW.
