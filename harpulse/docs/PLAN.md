# Harpulse -- design and status

Version 0.12.0, CLAP and VST3 for Linux, Windows and macOS, and an Audio Unit. 0.12.0 added a
seventh mode, Wheels; 0.11.0 a
sixth mode, Shapes; 0.10.0 a fifth mode, Bowls; 0.9.0 patterns that hold everything; 0.8.0 a fourth mode, Life; 0.7.0 the Audio Unit; 0.6.0 a third mode, Snow; 0.5.0 a second one, Rain; 0.4.0 added the VST3 and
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

## Rain (`engine/src/rain.rs`, `plugin/src/rain.rs`)

The second mode (user, 2026-12-28): taps let drops fall on strings, the string's length
is its note, drops bounce on. Two looks, strings and pins or bars and faucets; more
modes may follow.

- **The mode is state, not a parameter**, as are the look and the *layout* (taps and
  strings). A project or preset without a mode is a harp. All of it is in `Snapshot`,
  so presets, patterns, undo and projects have it.
- It is another way to trigger notes inside the same `Sequencer`; ringing, ending,
  keyboard mode, recording and jump detection are shared.
- **Time is in beats**, lengths are in parts of the field's width. Between two events a
  drop's path is a parabola, so events are solved for, not stepped: the block size makes
  no difference.
- **The same place in the song plays the same.** What is random about a drop comes from
  a hash of the layout's seed, the tap and the drop's number. After a jump the drops that
  would be in the air are worked out again (`Rain::seek`, with a budget).
- **What is in the air is heard** (user, 2026-12-29), in the snow as well: after a stop, or when
  a key is let go, it falls on and plays. Or it is gone at once: *tails* in the settings, the
  person's and not the project's (user, 2026-12-29). A drop keeps the grid its notes move to from the
  moment it fell, whatever its tap or *Grid* is set to since.
- Settings of what is selected are *props*: ids from 1000 that the editor's rows treat
  like parameters and the host never sees (`params::is_prop`).
- *Note Grid* is Auto by default: a sixteenth, or a faster tap's own pace. On a fixed
  1/16 a tap at 1/32 sounded no faster than 1/16 (user, 2026-12-28).
- **Resonance** (user, 2026-12-28): `Rain::pass_on` lets the strings answer that touch the
  one that was hit, breadth first by time, each once, down to a tenth of the hit. Which
  touch is worked out when the layout changes (`touching`). *After a time* is kept to the
  letter, *By length* follows Quantize but is never at once. Open strings answer, silent
  ones are damped. After a jump, drops are followed from further back, so that answers
  still under way are heard.
- The dice roll 24 arrangements, let each rain for 16 beats, and keep the one where most
  strings are hit.
- Heaviest case (16 taps at 1/64, 64 strings, 192 drops): 0.2 % of a core, 3 % while
  the weather is automated in every block; a jump takes 0.4 ms. Strings that
  a drop cannot reach are ruled out by the box around its path before anything is solved.

## Snow (`engine/src/snow.rs`, `plugin/src/snow.rs`)

The third mode (the user's idea, 2026-12-29): a random generator made of flakes. Everything
that is seen is heard, and the other way round.

- **Size is the note**, speed the loudness, deep snow muffles. The plough plays the hills:
  each of 16 patches of ground remembers the flake that fell there last.
- **The landing comes first.** Flakes have numbers, 16 to a beat; a hash of the seed and
  the number says when one lands (on the grid or not), how big and how fast it is and
  whether there is one at all, thinned out by *Snowfall* and the gusts. When it sets out
  and where it is meanwhile follow from that. So blocks of any size give the same notes.
- **The same place in the song plays the same.** After a jump the ground is worked out from
  the last plough that got across (`Snow::since`), or from 144 beats back, when everything
  older has settled away. That takes 1.5 ms at the very worst (eight flakes a beat at the
  slowest, without a plough), and less the sooner the plough comes.
- The seed is state (`snow-seed`), the rest are parameters 110 to 123; *Quantize*,
  *Note Grid* and *Always New* belong to the rain and the snow.
- By hand (`Touch`): flakes, gusts and the plough go to the audio thread through a queue
  and are heard while nothing runs. They are not part of the song.
- The picture (`Scenery`) is copied out while the editor is open, under `try_lock`.
  The night is mixed from the look's colours, so it is one in a light look, too.
- Left out for now: melting, snowmen, clouds.

## Life (`engine/src/life.rs`, `plugin/src/life.rs`)

The fourth mode (the user's idea, 2026-12-29): Conway's Game of Life on a board whose rows are
the notes of the tuning, the lowest at the bottom.

- **Sweep** is the main way: columns are steps, a generation a pass, and the first pass plays
  exactly the painting. **Births**: a generation a step, and only what is born plays.
- **The painting is generation 0 and state** (`"board"`, lines of `#` and `.`, the highest row
  first); the rest are parameters 124 to 134, *Always New* and *Chance*. The generation at a
  place in the song follows from the painting alone, so the same place plays the same. The dice
  for new cells and chance are thrown with a hash of the painting.
- **A jump goes through the generations again.** Rows are bits, so a generation takes some
  tens of nanoseconds a row, and the painting comes back after 4096 generations at the latest.
- **Painting while it plays** changes the generation that is seen, and that becomes the
  painting; cells that stay keep their age. After the next jump the song is what the new
  painting makes of it.
- Frozen is: the same as one or two generations before, twice or three times over. A lone glider or
  a pulsar never is.
- *Hold* takes what is seen into the painting, so that it is what is heard.
- Rows go up from *Lowest*; *Highest* has no say, a board has as many rows as it has.
- Left out for now: other rules than Conway's, edges that are not joined, a channel per age.

## Bowls (`engine/src/bowls.rs`, `plugin/src/bowls.rs`)

The fifth mode (the user's idea, 2026-12-30, inspired by Céleste Boursier-Mougenot's installation *Clinamen*; credited as
an inspiration only, at the user's word):
one to five round pools, bowls that float on them, swirls that keep them going.

- **Size is the note**, as in the snow; how hard they meet is the loudness.
- **The water is worked out in steps** of 1/16 beat (1/32 above 150 % current, 1/8 below 50 %) that
  begin at fixed places in the song, a step ahead of what is played. So blocks of any size
  give the same notes. The picture goes back from there to now.
- **The same place in the song plays the same.** Where bowls are depends on every clink there ever
  was, which no jump can go through. So the song is cut into stretches of 32 beats (64 in slow water,
  16 in fast, or as long as *Repeat*). Each begins with an arrangement made from the seed and its
  number, and in its last quarter the current takes every bowl to its place in the next one. Those
  that do not quite get there (3 % of a pool on average) are seen to glide the rest. A jump works out
  the stretch it lands in: 0.3 ms as a rule, some 10 ms with five pools of 24 bowls.
- **Quantize is physical:** bowls that touch stay together until the grid's next line, then ring
  and part, so that ear and eye agree.
- Sines, roots and powers are rounded (`sure`), because their last digits differ between systems, and
  a difference would grow with every clink.
- The seed is state (`water-seed`), the rest are parameters 180 to 199 and 204; *Quantize*,
  *Note Grid* and *Always New* belong to the rain and the snow, too.
- By hand (`Touch`): tapping, carrying, stirring and splashing go through a queue and are heard while
  nothing runs. They last until the next stretch begins.
- Left out for now: bowls that sink, a rim with a note of its own, pools of different sizes.

## Patterns (`engine/src/patterns.rs`, `plugin/src/core/bank.rs`)

Asked for by the user on 2026-12-29: a pattern is everything, notes of one's own switch them, they
can follow each other, and it can be chosen whether things start over.

- **The pattern that plays is the live state**, so there is nothing to store and an edit cannot be
  lost. Up to 0.8 a pattern was a stored copy; the first of the old kind that is loaded puts what
  plays into an empty place.
- **Notes do not switch in keyboard mode or while tuned to the keys held**, by the pattern that
  plays. A note that calls is swallowed. The notes are the project's, not a preset's.
- **The way is worked out from the start of the song** (`Conductor`), Random included, so the same
  bar has the same pattern. A pick holds until a stop or a jump.
- The block is split at a change: a note right on the bar plays the new pattern on that frame.
- **Running on**, drops, flakes and cells are carried over (`carry`) and meet the new settings;
  another mode joins where the song is. **Starting over** counts beats from the change.
- The clipboard is a file beside the settings, so that it reaches other instances. AURA's window
  kept Ctrl+V for itself, hence the patch in `third_party/aura-baseview`.

- **Init** (user, 2026-12-29) is a new instance: bank, notes and session parameters, one undo step
  (`Step::Project`). Look, controllers, dice and *Bypass* stay. *Reset* is only the pattern that plays.

## Shapes (`engine/src/shapes.rs`, `plugin/src/shapes.rs`)

The sixth mode (the user's idea, 2026-12-30): shapes drift about in a frame, turn and bounce off each
other, and play when their corners cross the edges of zones drawn there. Lines between them pass notes on.

- **Size is the note**, height the loudness. Corner `k` plays `k` times *Corner Step* further up the
  ladder and turns back at its ends (`shapes::rung`, for the engine and the picture alike).
- **Time is the bowls':** steps that begin at fixed places, stretches of 64, 32 or 16 beats or as long as
  *Repeat*, each with an arrangement of its own that all make for, places and angles, in its last quarter.
  A jump takes 0.4 ms as a rule, some 20 ms with 48 shapes at full speed.
- **Hits** are between real polygons (separating axes, one point, an impulse with its spin); a star hits as
  its hull. After one, every shape goes back to a speed of its own within a beat or two, so nothing ever
  stops or runs away.
- **Quantize is physical:** a corner catches the edge it crosses, draws it out and lets go at the grid's next
  line; shapes that are heard as they hit (*Hits Play*) stay together until then. What would be heard only in
  the next stretch is not caught, or a jump there would miss it.
- **Lines** carry a note in the time their length takes, rounded up to the grid. A note comes to every
  shape only once (`origins`), or a ring of lines would never fall silent.
- Zones, lines and the sizes given by hand are state (`Sketch`: `zones`, `links`, `sizes`, where `t2` is the second
  triangle), and so is the seed (`shape-seed`). The rest are parameters 210 to 231, with *Quantize*, *Note Grid* and
  *Always New*. The zone that is selected has settings with ids from 1200, see `rain.rs`.
- A zone that is moved plays the corners its edges meet; one that is new, or a pattern that takes over, begins
  with what is in it, in silence.
- Left out for now: shapes that change when they hit, zones that are not rectangles, snapping to a raster.

## Wheels (`engine/src/wheels.rs`, `plugin/src/wheels.rs`)

The seventh mode (2026-12-30): toothed wheels roll round in a ring and draw, and
their pens play the hoops and the lines they cross.

- **A pen's place is a function of the time**, so nothing has to be made for: a jump draws again what is on the
  paper. The ring has 96 teeth; a wheel with `t` closes after `t / gcd(96, t)` laps. A turn of the wheel has 64
  steps, straight lines between them, and the pen whose next step begins first is always the next, which is
  what makes blocks of any size play the same.
- **Hoops are ellipses.** Size is the note, height on the side the note above it (`wheels::rung`, for the engine
  and the picture alike), the speed of the pen the loudness.
- **Ink:** a pen plays its own lines or everyone's. Its note comes from how far out or how far up (*Ink Notes*)
  the crossing is. The paper is wiped when the figure closes, or a line dries after *Ink Lasts* laps. Several
  lines in one point at one moment count as few notes, not as many.
- **Quantize is physical**, as with the shapes: the pen draws the hoop out until the grid.
- Stopped, the wheels stand still and what is due still comes; started somewhere else, they jump.
- The hoops are state (`hoops`: `x`, `y`, `size`, `tilt`, `span`, `plays`, `channel`), the rest are parameters: 240 to
  242, and for pen `n` from 1 eight from `240 + 10 n`, with *Quantize* and *Note Grid*. The hoop that is selected has
  settings with ids from 1300. There is no seed: *Always New* means nothing here.
- Heaviest: 1000 blocks in 2 ms, a jump in 1 ms. Another *Lap* in every block draws everything again each time
  and takes 4 % of a core.
- Never call it by the name of the toy: that is a trademark.
- Left out for now: wheels that roll outside of the ring, wheels in wheels, rings with other numbers of teeth.

## Structure

`engine/` is the sequencer without any plugin code. `plugin/src/core` holds
parameters, state, presets, recording, window and the editor's logic, and
`plugin/ui/core` the controls and dialogs; neither knows about the harp.
`product.rs`, `table.rs`, `scene.rs`, `ui/harp.slint` and `ui/main.slint` make it
one, `rain.rs` and `ui/rain.slint` the rain, `snow.rs` and `ui/snow.slint` the snow,
`life.rs` and `ui/life.slint` the board of Life, `bowls.rs` and `ui/bowls.slint` the pools,
`shapes.rs` and `ui/shapes.slint` the frame with the shapes, `wheels.rs` and `ui/wheels.slint` the ring.
`scene.rs` passes everything on to whichever is on.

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
- [x] Rain, 15 presets
- [x] Resonance (user, 2026-12-28)
- [x] Rain tried in a DAW by the user
- [x] Snow, 14 presets
- [x] Snow tried in a DAW by the user
- [x] Audio Unit (user, 2026-12-29: producers on Logic Pro), held to the CLAP as the VST3 is
- [x] Life, 15 presets
- [x] Life tried in a DAW by the user
- [x] Patterns with notes, order and starting over (user, 2026-12-29), 2 presets
- [ ] Patterns tried in a DAW by the user
- [x] Bowls, 14 presets
- [ ] Bowls tried in a DAW by the user
- [x] Shapes, 14 presets
- [ ] Shapes tried in a DAW by the user
- [x] Wheels, 14 presets
- [ ] Wheels tried in a DAW by the user
- [ ] Audio Unit tried in Logic Pro
- [ ] Tried in a DAW on Windows and on macOS

## The Audio Unit

Logic Pro loads nothing else, and AURA makes none. free-audio's clap-wrapper v0.18.0
does (`au/`): the component is a thin host with the finished `Harpulse.clap` inside it.
Built from the outside like that, it needs nothing from the Rust side. Its type is `aumi`,
a MIDI processor, which Logic lists under *MIDI FX*; subtype `Hrpl`, manufacturer `Rvtr`,
all three permanent, as songs name them.

- **Our patch:** the wrapper gave every note time stamp 0, that is, the start of the audio
  buffer. A generator of polyrhythms cannot live with that. `AudioUnitProperties.h` asks
  for sample offsets, in both ways a host can take MIDI (`MIDIPacketList` and
  `MIDIEventList`).
- **Tests:** Apple's `auval`, then `selftest --au`: every preset plays what the CLAP plays,
  to a frame, half of them through each of the two ways; then the editor. All on GitHub's
  Macs, Intel and Apple Silicon (`tools/macos-au.sh`).

## The VST3

One library holds both formats. VST3 has no note effects as CLAP has them, so
there Harpulse is an instrument with a silent output, or hosts would not offer it.
AURA's VST3 layer passes notes and parameters, no controllers: MIDI learn and
passing controllers on need the CLAP or the Audio Unit. The class id is a hash of the plugin id.
