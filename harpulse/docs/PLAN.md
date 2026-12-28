# Harpulse -- design and status

Version 0.4.0, CLAP and VST3 for Linux, Windows and macOS. 0.4.0 added the VST3 and
the two other systems; 0.3.0 made Shift work everywhere: for
scrolling, in the middle of a drag, and while the host has the keyboard. 0.2.0 added the light/dark switch, the list of
looks and looks of one's own; 0.1.0 was the first version.

## The idea

Polyrhythms come from one simple thing: many notes on the same cycle, each a
little apart from the next. On a harp that can be seen and touched. Every note is
a string. A bead climbs it once per *climb*. Frets lie across all strings; a bead
that passes one that is on plucks its string there. The row of beads *is* the
rhythm: level it is a chord, leaning it is a run, bent it is a pattern.

## Geometry (`plugin/src/scene.rs`)

- Strings stand from x 196 to 1212, the lowest left and longest. The soundboard
  rises to the right, the neck falls in a curve.
- A place on a string is a part of its length, so everything that is level in
  time follows the shape of the harp: frets fan out to the left.
- Fret 1 lies a twenty-fourth of a climb above the soundboard, so that a bead is
  seen coming.
- Bead `i` is at `phase * rate(i) - offset(i)`, with
  `offset = i / step + i * lean + swing (every second) + turn` and
  `rate = 1 + drift * i / count`.
- A plucked string swings between soundboard and fret and between fret and neck,
  fading over the time it rings. Roots are red, fifths blue (fourths where there
  are none).

## What a pointer does

| Where | Press | Drag |
|---|---|---|
| Strings | plucks | bends the row with the chosen tool; Shift is finer |
| Pins in the neck | string on or off | several |
| Soundboard | plucks | sweeps |
| Fret buttons | fret on or off; right-click opens the table | |
| Beside a fret | octave up, down, none | |
| Words | list, or double-click to type | changes the value |

## Structure

`engine/` is the sequencer without any plugin code. `plugin/src/core` holds
parameters, state, presets, recording, window and the editor's logic, and
`plugin/ui/core` the controls and dialogs; neither knows about the harp.
`product.rs`, `table.rs`, `scene.rs`, `ui/harp.slint` and `ui/main.slint` make it
one.

## Status

- [x] Engine, plugin, harp, words and tabs, looks, 24 presets
- [x] Plucking by hand, also while nothing runs
- [x] Unit tests, CLAP self-test, all presets, editor driven on Xvfb
- [x] Light and dark: the switch goes between the light and the dark look last
  left (`Settings::switch`), and new instances start on that side
- [x] Manual
- [x] Tried in a DAW by the user (0.2.0, 2026-12-28)
- [x] VST3, held to the CLAP by the self-test: the same notes for every preset
- [x] Windows (tested under wine) and macOS (built and tested by GitHub)
- [ ] Tried in a DAW on Windows and on macOS

## The VST3

One library holds both formats. VST3 has no note effects as CLAP has them, so
there Harpulse is an instrument with a silent output, or hosts would not offer it.
AURA's VST3 layer passes notes and parameters, no controllers: MIDI learn and
passing controllers on need the CLAP. The class id is a hash of the plugin id.
