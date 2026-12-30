# Harpulse

A harp that plays polyrhythms. A bead climbs every string, and each fret it
passes plucks the string. Lean the row of beads and a chord becomes a run, a
run becomes a pattern, and the pattern another one. It makes no sound: send its
MIDI to an instrument.

![Harpulse](docs/images/main.png)

Or let it rain: taps drip on strings you put up anywhere, and every drop bounces from
one to the next.

![Rain](docs/images/rain.png)

Or snow: every flake plays as it reaches the ground, big ones low and small ones high.
Hills grow and muffle the notes, until a snow plough comes and plays them away.

![Snow](docs/images/snow.png)

Or let it live: paint cells on a board where every row is a note, and Conway's Game of Life
makes the next bar out of this one.

![Life](docs/images/life.png)

Or let bowls float: swirls carry them over one to five pools, and two that meet clink, big ones
low and small ones high. Inspired by *Clinamen*, an installation by Céleste Boursier-Mougenot; it
makes notes, not the sound of real bowls, and has no connection with the artist.

![Bowls](docs/images/bowls.png)

Or let shapes drift: triangles, squares and stars turn, bounce off each other and play with every
corner that crosses the edge of a zone you draw, and lines pass their notes on.

![Shapes](docs/images/shapes.png)

Or let wheels roll: they go round in a toothed ring and draw stars and flowers, and their pens play
every hoop they cross, or the lines on the paper.

![Wheels](docs/images/wheels.png)

**CLAP and VST3 for Linux, Windows and macOS, and an Audio Unit for Logic Pro.** 0.12.0.

- 1 to 96 strings in 64 tunings, with 60 scales and one you draw on a keyboard;
  or tuned to the keys you hold
- Bend the row of beads right on the strings: lean, swing, drift and turn
- Eight or sixteen frets, each with a channel, an octave or any octave
- Pluck strings with the mouse, or sweep along the soundboard
- The pattern as a sentence whose words are the controls
- A climb from a quarter beat to 128 beats, locked to the song position
- Rain: up to 16 taps with rates of their own and 64 strings or bars, with gravity,
  tilt, wind and bounce to automate; the same bar still always plays the same
- Snow: up to eight flakes a beat, with wind, gusts, hills and a plough; endless, or the
  same few bars again and again
- Life: a board of 8 to 32 rows and columns, swept by a playhead or played as cells are born,
  with gliders and other shapes to stamp; held still, it is a step sequencer
- Bowls: up to 24 on each of five pools, with swirls, a current from slow to fast and a MIDI
  channel for every pool; ring, push and stir them by hand
- Shapes: six kinds, up to eight of each, with a note for every corner; eight zones to draw, move and
  stretch, and lines along which notes run from one shape to the next
- Wheels: four pens in wheels with 24 to 84 teeth, ten hoops to draw, stretch and tilt, and ink that plays
  when it is crossed
- Keyboard mode: the harp plays from the key you hold
- Sixteen patterns that hold everything, called by MIDI notes or following each other by
  themselves, running on or starting over
- Undo, dice for every value with lists of what they may roll
- MIDI recording, to a file or dragged straight onto a track
- MIDI learn, 112 presets, a window of any size
- Light and dark at a click, twelve looks, and colours of your own

The manual is [docs/manual.md](docs/manual.md), design and status are in
[docs/PLAN.md](docs/PLAN.md).

## Build

Everything runs in a Podman container (`devbox/Dockerfile`):

```sh
./install.sh                       # build, test, install to ~/.clap and ~/.vst3
./devbox.sh cargo test --release   # any command inside
```

| Script | What it does |
|---|---|
| `tools/bundle.sh` | builds `build/Harpulse.clap` and `.vst3`; `--windows` for Windows, `--gl` the variant for Xvfb |
| `tools/windows-test.sh` | tests the Windows build under wine |
| `tools/editor-shot.sh` | opens the editor on a private Xvfb, drives and photographs it |
| `tools/make-screenshots.sh` | the manual's pictures |
| `tools/make-manual.sh` | the manual as PDF and HTML |
| `tools/release.sh` | the archive for one system, `dist/Harpulse-<version>-Linux.zip` |

A build takes four cores; `DEVBOX_JOBS=16 ./devbox.sh ...` gives it more.

macOS can only be built on a Mac. `.github/workflows/harpulse.yml` does it, and
makes the releases: a pushed tag `harpulse-v<version>` builds and tests all three
systems and publishes them with the notes in `docs/releases/<version>.md`.

## Layout

- `engine/` -- the sequencer: tunings, scales, timing, MIDI file. No plugin
  code, no dependencies.
- `plugin/` -- the plugin, CLAP and VST3 in one library, on [AURA](https://github.com/LX-Audiolabs/aura)
  and its Slint editor. `src/core/` and `ui/core/` know nothing of a harp;
  `src/scene.rs` and `ui/harp.slint` are the harp, `src/rain.rs` and `ui/rain.slint`
  the rain, `src/snow.rs` and `ui/snow.slint` the snow, `src/life.rs` and
  `ui/life.slint` the board of Life, `src/bowls.rs` and `ui/bowls.slint` the pools,
  `src/shapes.rs` and `ui/shapes.slint` the shapes, `src/wheels.rs` and `ui/wheels.slint`
  the wheels.
- `au/` -- the Audio Unit: free-audio's [clap-wrapper](https://github.com/free-audio/clap-wrapper),
  with a patch of ours, around the finished CLAP.
- `tools/selftest/` -- a small CLAP, VST3 and Audio Unit host that tests the built plugin.

## Licence

GPL-3.0-or-later (`LICENSE`, `COPYING`), because AURA is. The typeface is
Alegreya Sans, under the SIL Open Font License.
