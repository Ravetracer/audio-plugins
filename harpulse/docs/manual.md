---
accent: #C2301F
tagline: A harp that plays polyrhythms
subtitle: MIDI generator for Linux, Windows and macOS
---

# {{PLUGIN}} — manual

*A bead climbs every string, and each fret it passes plucks the string.*

Version {{VERSION}}

---

[TOC]

## 1. What it is

Harpulse makes MIDI, not sound. It is a harp with up to 96 strings, the lowest
and longest on the left. On every string a bead climbs from the soundboard to the
neck, over and over. Lines lie across the strings: the frets. When a bead passes a
fret that is on, its string is plucked.

If all beads are level, the strings sound together. Let the row lean, and they
sound one after the other. Lean it further and the beads wrap around: the run
folds into a pattern, and a little further into another one.

![The window, playing the preset Slow Wave](images/main.png)

## 2. Setting it up

Harpulse comes as CLAP and as VST3. Take the CLAP if your host can load it.
Copy the file or folder to its place and let the host scan for plugins:

| System | CLAP | VST3 |
|---|---|---|
| Linux | `~/.clap/` | `~/.vst3/` |
| Windows | `C:\Program Files\Common Files\CLAP\` | `C:\Program Files\Common Files\VST3\` |
| macOS | `~/Library/Audio/Plug-Ins/CLAP/` | `~/Library/Audio/Plug-Ins/VST3/` |

On macOS the download has to be cleared in the Terminal once, as `INSTALL.txt`
explains.

**The CLAP** is a note effect: notes go in, notes come out, audio passes through
untouched. In Bitwig Studio, put it on an instrument track, before the
instrument. In other hosts, put it before the instrument in the same chain, or on
a track of its own and send that track's MIDI to the instrument.

**The VST3** is loaded as an instrument that stays silent. Give it a track of its
own, and let the instrument that should play take its MIDI from that track. The
VST3 gets notes but no controllers, so *MIDI learn* works in the CLAP only.

Then press play. Harpulse follows the host's transport and tempo from the
start. To play without the transport, switch *Follow host* off and press *Play*.

## 3. Playing with the strings

**Bend the row of beads.** Choose a tool under the harp, then drag up or down
anywhere on the strings. The bead you took stays under the pointer.

- **Lean** — each bead a little further behind the one before it.
- **Swing** — moves every second bead.
- **Drift** — high strings climb faster, or slower below zero. The pattern keeps
  changing, and comes back after as many climbs as there are strings or a
  multiple of that.
- **Turn** — moves all beads together.

Hold **Shift** to go ten times finer, from the start or in the middle of a drag.
Scrolling over the strings or a tool moves the value in steps, with Shift in
steps a tenth as big. Double-click a tool to set it to zero.

**Pluck by hand.** Click a string to pluck it, or drag along the soundboard to
sweep over the strings. This works whether or not anything is running.

**Silence strings.** Click a pin in the neck to switch its string off or on; drag
along the neck for several. The beads of silent strings are hollow. The *Shape*
tab has buttons for all strings on, every other one, the reverse, and chance.

## 4. Frets

Click a number in the pillar to switch that fret on or off. Every bead plucks its
string at every fret that is on, so two frets play everything twice in a climb.

Beside each fret that is on stands what it does to the notes. Click it for an
octave up, an octave down, or neither. *Frets* at the top, or a right-click on a
fret, opens the table with a MIDI channel and any octave for each. *Any octave*
picks a new one for every note, from those marked with the dice in the octave
list.

![The frets, with a channel and an octave each](images/frets.png)

**Eight or sixteen.** The switch *8 | 16* adds eight more frets, each halfway
between two of the first. They are drawn smaller and are called after the fret
below them: 2+ lies between 2 and 3. With a climb of four beats, eight frets are
eighths apart and sixteen are sixteenths. Switching back to eight silences those
in between but keeps their settings.

## 5. In words

The sentence at the top right says what the harp is doing, and its underlined
words are controls. Drag one, scroll over it, or double-click it to type a value.
Click *Minor Pentatonic*, *all notes* or *4 beats* for a list.

The other tabs hold the same values and the rest of them as plain rows:

- **Drag** a value left and right, or up and down. Hold **Shift**, at any
  point, to go ten times finer.
- **Scroll** over a value to move it step by step, with **Shift** in steps a tenth
  as big.
- **Double-click** a value to type one. Notes may be typed as names (`F#3`),
  lengths in milliseconds (`80 ms`).
- The **dice** beside a value rolls that one. A dice in a list says whether a roll
  may land on that entry: switch off what you never want.
- **Right-click** a value, a tool or a word for more: reset it, teach it a MIDI
  controller, add it to the big dice, or keep it when a preset loads.

The dice at the top right rolls everything whose dice is coloured. Undo and redo
cover every change to the music.

![The tuning tab, with some strings silent](images/tuning.png)

## 6. Tuning

- **Tuning** — the notes the strings are made of, from *Lowest* up: scales,
  chords, stacked intervals. They repeat an octave or more higher until they
  reach *Highest*, then start again at the bottom.
- **Tune to the keys held** — the keys you hold are the tuning. When you let go,
  the last chord stays.
- **Strings** — 1 to 96.
- **Key** and **Scale** — a filter over the tuning. Only notes of the scale get
  through; if none would, they move to the nearest one that does. Click the keys
  under the scale to make your own.
- **Lowest** and **Highest** — the range. *Move both together* keeps their
  distance.
- **Octaves** — everything up or down.

Strings of the root are red and those of the fifth blue, as a harpist's eye
expects of C and F. Where a tuning has no fifths, the fourths are blue.

## 7. Time and touch

- **Climb** — how many beats a bead takes from bottom to top.
- **Tempo from the host** — or your own *Tempo* when it is off.
- **Ring** — how long a note is held, in seconds, or, with *Ring in parts of a
  climb*, as a fraction of a climb.
- **Softest** and **Hardest** — with *Vary in between*, each pluck gets a velocity
  from this range. Without it, notes play at *Hardest*; in keyboard mode they
  follow your velocity, kept within the two.
- **Chance** — how often a bead plucks its string at a fret.
- **Step** (on the *Shape* tab) — sets the beads apart by an even part of a climb,
  before lean is added: at 1/16, sixteen strings fill the climb.
- **Snap to a grid** — lean, swing and turn move in steps of the *Grid*.

## 8. Transport and patterns

- **Follow host** — plays and stops with the transport. The beads are locked to
  the song position: the same bar always plays the same.
- **Play** — starts and stops by hand, when neither the host nor the keyboard
  does it.
- **Downwards** — the beads fall instead.
- **Keyboard** — plays while a key is held, with that key as the lowest string.
  This works whether or not the transport runs.
- **Restart** — begins again with every start, or with every key in keyboard mode.

While keys matter, in keyboard mode or when the strings are tuned to the keys
held, a small keyboard appears under the sentence. It shows what sounds and can
be played with the mouse.

**Patterns.** The buttons A to H store the whole setting. Click an empty one to
store, a full one to go back to it, and Shift-click to store over it. While the bin
is on, a click empties one. Patterns are saved with the preset and the project.

## 9. MIDI recording

*Record MIDI* records what Harpulse plays while it plays. Press it again to
stop. Then drag *Drag MIDI* onto a track or into a folder, or save the file with
the button beside it. The recording starts on a bar line of the song, so it lands
where it was played.

## 10. Presets

![The preset browser](images/presets.png)

A click on the name opens the browser; a click on a preset loads it. Search looks
at names, authors and descriptions. Presets of your own can be renamed,
duplicated, exported and removed; removed ones move to a folder `.removed` inside
the preset folder, and nothing is deleted.

The preset folder is `~/.local/share/Harpulse/Presets` until you choose another
in the settings. Presets are text files ending in `.harpulse`.

{{PRESET_LIBRARY}}

## 11. Colours and the harp alone

![Colours](images/look.png)

**Light or dark.** The moon at the top right turns the window dark, and the sun
turns it light again. Each side comes back in the colours you left it with, and new
instances start on the side you chose last.

**Looks.** The drop beside it opens the colours. Click one of the twelve looks to
put it on.

**Colours of your own.** The whole window is drawn from the four colours in the bar:
background, wood, and the strings of the root and the fifth. Click one to change it,
or let the dice roll new ones; right-click a colour to leave it out. *Keep this one*
puts the result among the looks, with room for seven. To remove one of yours,
right-click it and then click *Remove?*.

Looks can also be exported and imported (`.harpulselook`), and the pin makes the
present one the look of every new instance. A project keeps its own.

The eye hides everything but the harp, which can still be played. The drop in the
corner brings the colours, and with them the eye, back.

![Only the harp](images/focus.png)

## 12. MIDI controllers

This chapter is about the CLAP; the VST3 gets no controllers.

Right-click a value, choose *Learn a MIDI controller*, and move the controller. A
small dot marks rows that have one. Controllers that are not bound to anything
pass through to the instrument, as do pitch bend and pressure. *Bypass*, beside
the name, passes everything through and plays nothing.

## 13. Parameters

These are the parameters the host sees and can automate.

{{PARAMETER_REFERENCE}}

## 14. Licence

Harpulse is free software under the GNU General Public License, version 3 or
later. It is built on the AURA framework by LX Audiolabs, with the user interface
in Slint and the typeface Alegreya Sans by Huerta Tipográfica (SIL Open Font
License).
