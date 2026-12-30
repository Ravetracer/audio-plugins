---
accent: #C2301F
tagline: A harp that plays polyrhythms, and rain, snow, life, bowls, shapes and wheels that do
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

The switch *Harp | Rain | Snow | Life | Bowls | Shapes | Wheels* under the name turns it into something else:
drops that fall on strings and bounce off, flakes that play as they reach the ground, a board
of notes that lives by the rules of the Game of Life, bowls that float on water and clink,
shapes that drift through zones and play with their corners, or wheels that roll and draw, and play what
their pens cross. Chapters 10 to 15 are about those; most of the others are true for all seven.

![The window, playing the preset Slow Wave](images/main.png)

## 2. Setting it up

Harpulse comes as CLAP, as VST3 and, on macOS, as an Audio Unit (AU). Take the CLAP if
your host can load it, and the Audio Unit for Logic Pro. Copy the file or folder to its
place and let the host scan for plugins:

| System | Format | Folder |
|---|---|---|
| Linux | CLAP | `~/.clap/` |
| | VST3 | `~/.vst3/` |
| Windows | CLAP | `C:\Program Files\Common Files\CLAP\` |
| | VST3 | `C:\Program Files\Common Files\VST3\` |
| macOS | CLAP | `~/Library/Audio/Plug-Ins/CLAP/` |
| | VST3 | `~/Library/Audio/Plug-Ins/VST3/` |
| | AU | `~/Library/Audio/Plug-Ins/Components/` |

On macOS the download has to be cleared in the Terminal once, as `INSTALL.txt`
explains.

**The CLAP** is a note effect: notes go in, notes come out, audio passes through
untouched. In Bitwig Studio, put it on an instrument track, before the
instrument. In other hosts, put it before the instrument in the same chain, or on
a track of its own and send that track's MIDI to the instrument.

**The VST3** is loaded as an instrument that stays silent. Give it a track of its
own, and let the instrument that should play take its MIDI from that track. The
VST3 gets notes but no controllers, so *MIDI learn* does not work there.

**The Audio Unit** is a MIDI effect. In Logic Pro, create a software instrument track,
click the *MIDI FX* slot above the instrument in the channel strip, and choose *Audio
Units > Ravetracer > Harpulse*. It plays the instrument below it. Harpulse is not among
Logic's instruments or audio effects. GarageBand has no slot for MIDI effects.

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

## 8. Transport

- **Follow host** — plays and stops with the transport. The beads are locked to
  the song position: the same bar always plays the same.
- **After a stop**, or when you let go of the key, drops and flakes that are in the air still
  land and play, and bowls and shapes drift on and play until they lie still. If you want silence at once,
  switch off *Drops and flakes in the air still land, and bowls and shapes play until they lie still* in the
  settings (the sliders at the top right); then it all ends when it stops.
  This is your own setting for every project. Where a host runs each plugin in a process of its
  own, other open instances take it over when their window is next opened.
- **Play** — starts and stops by hand, when neither the host nor the keyboard
  does it.
- **Downwards** — the beads fall instead.
- **Keyboard** — plays while a key is held, with that key as the lowest string.
  This works whether or not the transport runs.
- **Restart** — begins again with every start, or with every key in keyboard mode.

While keys matter, in keyboard mode or when the strings are tuned to the keys
held, a small keyboard appears under the sentence. It shows what sounds and can
be played with the mouse.

## 9. Patterns

![The page Patterns, with the preset Four Chords](images/patterns.png)

A pattern holds everything: the mode, the tuning, the strings, taps, cells, bowls or shapes, and all the
other settings. There are sixteen, A to P. They are in the bar at the bottom and, with all that
belongs to them, on the page *Patterns* of each mode. Projects and presets keep them.

**What you change belongs to the pattern that plays**, the one with the red frame. There is
nothing to store.

- **Click** a pattern to go there. An empty one begins as a copy of what plays.
- **Right-click** one to see and set what is on the page for it, without going there.
- **Copy** by dragging a pattern onto another, with the buttons, or with *Ctrl+C* and *Ctrl+V*
  after a click or a right-click on one. This also works from one open Harpulse to another.
- **Clear** (or *Delete*) empties a pattern. *Undo* brings it back.

**Called by a note.** Every pattern can have a MIDI note that changes to it. Press *Learn* and
play the note, or double-click *is called by* and type it. The button with the keys gives all
sixteen patterns a note, one after the other, from that of A or from C1. The cross takes all of
them away. A note that calls a pattern does nothing else.

> **Notes do not change patterns in *Keyboard* mode or while the strings are tuned to the keys
> held.** There the keys you play are the music. This goes by the pattern that plays: once you are
> in one like that, leave it with the mouse, by automation or with *One after another*.

**Change** says when a pattern you call takes over while something plays: *At once*, *On the next
beat*, *On the next bar*, or *At its end*, when the one that plays has had all its bars. Until
then its frame blinks.

**Start over** says what happens to what is under way:

- *Off*: everything runs on. The beads are where the song is, drops and flakes in the air keep
  falling, Life's cells live on, bowls and shapes drift on, all with the settings of the new pattern. A drop that was
  let go in one pattern plays a string of the next.
- *On*: the new pattern begins from its start, with a clear sky, the beads at the soundboard,
  or the board as you painted it.

**One after another** lets patterns follow each other by themselves. Each plays for its number of
bars; *Then comes* the next one, the first one, one at random, or none: *Stay here*. The song always
begins with the first pattern that is not empty, and the same bar always plays the same pattern,
wherever you start. If you pick another one while it plays, it goes on from there until you stop
or jump.

Your host can automate all of this: *Pattern*, *Advance Patterns*, *Change Pattern* and *Start Over*
are parameters.

## 10. Rain

![Rain, playing the preset First Drops](images/rain.png)

Taps hang in a beam and let drops fall. Where a drop hits a string, the string
plays, and the drop bounces off to the next one, or past all of them. The longer a
string, the lower its note; the harder the drop, the louder.

**Two looks.** *Strings | Bars* shows the same thing as strings between pins, or as
bars under faucets. They play alike.

**Strings.** Drag in the free space to put one up. Drag it to move it, and its ends to
turn and stretch it, with Shift only to stretch. Double-click it to make it silent: drops
still bounce off. Once more and it is open, so that they fall through; a third time and
it plays again. Right-click plucks it.

**Taps.** Click the beam to hang one there. Drag it along, or down from the beam:
a drop starts where its tap ends. Double-click shuts and opens it. Right-click lets a
single drop fall, also while nothing runs.

**The scroll wheel** turns the selected string by five degrees, with Shift by half a
degree, and changes how often the selected tap drips.

**Several at once.** Shift-click adds to the selection. The arrow keys move what is
selected, with Shift finely; Delete removes it, Ctrl D copies it, Ctrl A takes
everything, Escape nothing.

What is selected has its settings at the lower right. They apply to all of it:

| A string | |
|---|---|
| Note | by its length, or always the one you pick |
| What drops do | play it, bounce off in silence, or fall through |
| Length, Angle | the same as dragging its ends |
| Plays ... of | 1 of 3 plays for every third drop of a tap |
| Channel | the MIDI channel of its notes |

| A tap | |
|---|---|
| Every | the time between two drops as a note: 1/4, dotted 1/4., triplet 1/4T |
| Drops, in beats | any other rate: 5 in 4 beats |
| Falls ... of | 3 of 4 leaves out every fourth drop |
| Later | drops fall after the beat, in parts of the time between two |
| Chance | how often a drop falls at all |
| Push, Aim | speed a drop starts with, and where to |
| Channel | the MIDI channel for all that its drops play, instead of the strings' |

The pin locks something: neither the pointer nor the dice move it.

**Weather** is what all drops share, and can be automated:

- **Gravity** — at 100 % a drop falls down the whole field in two beats. Time
  goes in beats, so a faster song rains faster.
- **Tilt** — which way is down.
- **Wind** — gives every drop a push of its own to one side.
- **Bounce** — how high drops jump off what they hit.
- **Quantize** and **Grid** — how far notes move to the grid, and which one. At 0 %
  they play when the drop hits. *Auto* is 1/16, and for a tap that drips faster its own
  rate. On a grid coarser than a tap, several of its drops play as one note.
- **Another rain every time** — off, the same place in the song always plays the
  same, however you get there. On, wind and chance fall differently with every start.

**Resonance** passes a hit on. A string that crosses or touches the one that was hit
answers, then those that touch this one, and so on. Every string sounds once for a hit.
Small rings mark the places where strings touch.

- **Answer** — *Off*, *At once*, *After a time* or *By length*. At once, strings through
  one point are a chord. After a time, a row of them is a run. By length, long strings
  take longer to answer than short ones.
- **After** — the time from one string to the next, as a note value. By length it is what
  the longest possible string takes; a string of half that length takes half as long, and
  *Quantize* moves the answers to the grid.
- **Strength** — what is left of a hit after every step. Answers get softer, and stop
  when less than a tenth is left: at 50 % after three steps, at 100 % never.

Strings that drops fall through answer too, so you can hang up some that only ever
resonate. Silent ones neither answer nor pass anything on. While resonance is on, the
dice hang about half of the strings across others.

![Resonance: long strings that no drop hits answer the short ones](images/resonance.png)

*Tuning* and *Playing* hold what the harp has too. *Lowest* is what the longest
possible string plays and *Highest* the shortest. In keyboard mode it rains while a key
is held.

**Dice.** *New strings* and *New taps* hang others. The dice at the top right does both
and rolls every value whose dice is coloured. They try out what they roll and keep an
arrangement in which most strings are hit.

![Bars and faucets, with a bar selected](images/bars.png)

## 11. Snow

![Snow, with the plough on its way](images/snow.png)

Flakes sink from the sky, and each plays a note when it reaches the ground. **Its size is
its note**: big flakes are low, small ones high. **Its speed is its loudness**: the
faster it lands, the louder. Flakes that play the root are drawn in the colour of the
root, those of the fifth in that of the fifth.

**Snow piles up.** Where flakes land, hills grow, and in deep snow a note is softer than on
the bare road.

**The plough** comes by from time to time and clears it all away. Every hill sounds once
more as the blade gets to it, with the note that fell there last, so its way across is a
run made of what you have just heard. Afterwards the road is bare and the notes are clear.

**With the mouse:**

- **Click** in the sky to let a small flake go. **Hold** the button and it grows, to a
  lower and lower note, which is written above it; let go and it falls.
- **Drag** through the sky for a gust of wind.
- **Scroll** over the picture to change the steady wind, with Shift finely.
- **Click the plough** to send it out, or press *Send the plough*.

All of this works, and is heard, while nothing runs, too.

**Snow** is what falls:

- **Snowfall** — how many flakes land in a beat, more or less.
- **Flake size** — whether there are more small flakes or more big ones.
- **Repeat** — the same flakes come again every 4, 8, 16 or 32 beats. Hills, wind
  and the plough still make a difference to how they sound.
- **Quantize** and **Grid** — how far landings move to the grid, and to which. *Auto*
  is 1/16, or 1/32 for more than four flakes a beat.
- **Other snow every time** — off, the same place in the song always plays the same,
  however you get there. On, every start brings other snow.
- **Fall speed** — at 100 % a flake sinks for about four beats.
- **Some faster** — how much flakes differ in speed, and so in loudness.
- **Flutter** — how far they sway on the way down.
- **Wind** — to the left below zero, to the right above.
- **Gusts** — it snows harder and louder when it blows, and less in between.

**Ground** is what becomes of it:

- **Plough** — *Only by hand*, *By chance*, or every 8 to 128 beats. By chance it sets
  out at about one in three of the places it could, which are 16 beats apart.
- **Takes** — how many beats it needs from one side to the other.
- **Plays what lies there** — off, it clears the road in silence.
- **Snow muffles** — how much softer notes get in deep snow.
- **MIDI channels** — one for the flakes and one for the plough, which can have an
  instrument of its own.

*Tuning* and *Playing* hold what the harp has too. *Lowest* is what the biggest flake plays
and *Highest* the smallest. In keyboard mode it snows while a key is held; with *Tune to
the keys held* it snows your chord.

*New snow* rolls the dice for every flake to come and leaves the settings alone. The dice at
the top right does both.

## 12. Life

![Life, swept by its playhead](images/life.png)

A board of cells on which every row is a note, the lowest at the bottom, always in your key.
You paint the first generation; every one after it follows from John Conway's Game of Life:

- A cell with two or three neighbours lives on.
- With fewer or more, it dies.
- Where a free place has exactly three neighbours, a cell is born.

Neighbours are the eight cells around one. The edges are joined: what leaves at the top comes
in at the bottom, and what leaves on the right comes in on the left.

**What plays** is the first thing to choose:

- **Sweep** — the columns are steps in time. A playhead goes across and plays the cells it
  meets, and with every pass comes the next generation. The first pass plays just what you
  painted.
- **Births** — every step is a generation, and the cells that are born in it play. This is
  faster and wilder, and shapes that only stand there are silent.

New cells have the colour of the root and turn darker as they grow old; those that play light
up. Sweep plays new cells loud and old ones softer. Sounds that die away quickly suit all this
best, plucks above all; for pads, see *Join neighbours* below.

**With the mouse:**

- **Click** or **drag** on the board to paint cells. Start on a cell to take cells away.
- **The shapes** above the board are stamps: *Glider* and *Spaceship* travel, *Blinker*,
  *Beacon* and *Pulsar* stay and beat, *R-pentomino* and *Acorn* are small and grow into a
  great deal. Click one, then the board; scroll to turn it, and press Escape for the pen.
- **Drag along the names** on the left to play the rows by hand.
- **Arrow keys** move everything on the board.
- *Random* throws other cells, as many as there are, and *Clear* takes all of them away.

While it plays you paint into the generation you see, and that becomes the painting
everything starts from. *Keep this* does the same without a change. When it stands still, you
see the painting, and *Get the last* brings back the generation that played last.

**Board:**

- **Step** — from one column to the next, or from one generation to the next with *Births*.
- **Columns** and **Rows** — from 8 to 32. Sixteen columns of 1/16 are a bar; with eleven or
  twelve, each pass begins somewhere else in it. Cells outside a smaller board are kept.
- **Density** — drag it to add cells at random, or to take some away.
- **Hold this generation** — the board stays as it is and is a plain step sequencer. With
  *Births*, nothing is born, so nothing plays.

**Generations:**

- **When it dies out** — or stands still, or only goes back and forth: *Start again* brings
  the painting back, *Sprinkle cells* throws in a few new ones, *Let it end* leaves it at that.
- **Start over** — brings the painting back after so many generations, whatever is there. So
  you can have the same few bars again and again.
- **Other dice every time** — for the new cells and for *Chance*. Off, the same place in the
  song always plays the same.

**Notes:**

- **At most** — how many notes may start at once. The youngest cells come first.
- **Softer with age** — how much a cell loses as it grows old.
- **Join neighbours** — cells side by side become one long note. With *Births* it is called
  *As long as a cell lives*, and that is how long the note is held.

*Tuning* and *Playing* hold what the harp has too. The bottom row is *Lowest*, and the rows go up
from there through the tuning. With *Tune to the keys held* the rows are your chord.

## 13. Bowls

![Bowls on three pools](images/bowls.png)

China bowls float on round pools. Swirls carry them about, and two that meet clink. Each bowl is
a note of your tuning: **the bigger, the lower**. The harder they meet, the louder it is.

Bowls with the root of the tuning have a rim in the one colour of the strings, those with the fifth
in the other. A bowl that is heard lights up.

**With the mouse**, also while nothing plays:

- **Click a bowl** to ring it. A right-click does the same.
- **Drag a bowl** into the others, or let go of it on the way to give it a push.
- **Drag through the water** to stir it.
- **Click the water** to push away the bowls around that place.
- **Scroll** for a faster or a slower current.

**Pools:**

- **Pools** — one to five.
- **Bowls in 1** to **5** — how many float on each, up to 24. More of them meet much more often:
  with twice as many you hear about three times as much.
- **Channel** — each pool can play on a MIDI channel of its own.
- **Bowl size** — mostly small bowls or mostly big ones.
- **Sort them by size** — the big bowls in the first pool and the small ones in the last, so that
  each pool has a register of its own. With a channel for each you get a bass, a middle and a top.

**Water:**

- **Swirls** — how many there are in each pool, one to eight. A single one turns everything around
  the middle; several pass the bowls from one to the next.
- **Current** — how fast the water goes, and the bowls with it. This changes how much you hear more
  than anything else but the number of bowls.
- **Wander** — how far the swirls move about.
- **Attraction** — bowls that come close pull each other together. They float in clusters and clink
  more, and more softly. At 0 they only meet by accident.
- **Rebound** — how far they spring apart.
- **Hard rim** — bowls ring at the rim of the pool, too. Off, the water carries them past it.

**Clinks:**

- **Plays** — *Both bowls*, or only *The smaller* or *The bigger* one, which gives half the notes.
- **Quantize** and **Grid** — bowls that touch stay together until the next line of the grid, and
  there they ring and part. At 0 % they ring as they meet.
- **Repeat** — the same clinks again every 4, 8, 16 or 32 beats.
- **Other water every time** — off, the same place in the song always plays the same, however you
  get there. On, every start brings something else.

Towards the end of every eight bars, or of each repeat, the water brings the bowls to where the next
part begins. That is how you can start anywhere in the song and hear what belongs there. What you do
to the bowls by hand lasts until then. In slow water a part is sixteen bars, in fast water four.

*New water* rolls the dice for the bowls, the swirls and where everything floats, and leaves the
settings alone. *Tuning* and *Playing* hold what the harp has too: *Lowest* is what the biggest bowl
plays and *Highest* the smallest. With *Tune to the keys held* the bowls are your chord.

This mode is inspired by *Clinamen*, an installation by the artist Céleste Boursier-Mougenot, in which
china bowls drift on pools of water and ring as they touch. Only the idea comes from there: Harpulse
makes notes, not the sound of real bowls, and has no connection with the artist.

## 14. Shapes

![Squares, a hexagon and stars drifting through two zones](images/shapes.png)

Circles, triangles, squares, pentagons, hexagons and stars drift about in a frame, turn, and bounce
off each other and off the frame. In the frame are zones, and **every corner that crosses the edge of
a zone plays**: a triangle has three notes, a square four, a star five, and a circle one, in its middle.
A shape that turns on its way in plays its corners one after the other.

**The bigger a shape, the lower it is.** Its first corner has the note that is written on it; each
of the others is a few notes of the tuning further up (*Corner step*). A dot on every corner shows
in the colours of the strings where the root and the fifth are. **The further up in the frame a corner
crosses, the louder it is.**

An edge is a string: the corner that catches it draws it out, and at the next line of the grid it
lets go. That is when you hear it.

**With the mouse**, also while nothing plays:

- **Click a shape** to play it. A right-click does the same.
- **Drag a shape** through a zone, into the others, or let go of it on the way to throw it.
- **Scroll on a shape** to make it bigger or smaller, and with that lower or higher. Hold *Shift* for
  small steps. Scroll anywhere else for the speed of all of them.
- **Drag in free space** to draw a zone. With *Shift* you can do that inside another one, too.
- **Drag a zone** to move it, its edges and corners to stretch it. The arrow keys move the one that is
  selected, *Delete* removes it. An edge that you move over a corner is played by it.
- **Drag from shape to shape with Shift**, or while *Link* is on, to draw a line between them. The
  same again takes it away.

**Shapes:** how many there are of each, up to eight, and the MIDI channel each kind plays on. *Size*
makes most of them small or most of them big.

**The selected zone**, on the same page:

- **Plays** — corners *Coming in*, *Going out*, or *Both ways*.
- **Octaves** — everything played here, up or down.
- **Channel** — a MIDI channel of its own, or that of the shape. With a zone for the bass and one for
  the bells, the same shapes play two instruments.

There can be eight zones, and they may overlap. Then a corner plays in each.

**Motion:**

- **Speed**, **Spin** and **Bend** — how fast shapes drift and turn, and how much their ways curve.
- **Repeat** — the same ways again every 4, 8, 16 or 32 beats.
- **Other ways every time** — off, the same place in the song always plays the same, however you get
  there. On, every start brings something else.

**Notes:**

- **Corner step** — from one corner to the next, in notes of the tuning; below 0 they go down. At 0
  a shape has one note, and rolls it.
- **Hits play** — *Shapes* that hit each other are heard as well, or *Shapes and frame*. Those that hit
  stay together until the next line of the grid, and there they play and part. Without any zones this
  is a game of billiards.
- **Quantize** and **Grid** — where notes are heard. At 0 % an edge sounds as soon as it is touched.

**Lines:** when a shape plays, the note runs along its lines, and who is at the other end answers when it
arrives. The longer the line, the later the answer.

- **Play** — *Nothing*: lines are only to look at. *The next shape* answers, or the note runs *On and on*
  from there. It comes to every shape only once.
- **Their speed** — how fast notes run.
- **Strength** — what is left of a note after every line.

*New shapes* rolls the dice for their sizes and ways; zones and lines stay. *Join all* draws one line
through all of them, from the biggest to the smallest, so that a note that runs along it climbs.
*Cut all* takes the lines away.

Towards the end of every eight bars, or of each repeat, the shapes make for where the next part begins,
as the bowls do. That is how you can start anywhere in the song and hear what belongs there. What you do
to shapes by hand lasts until then; zones, lines and sizes stay as you set them. With slow shapes a
part is sixteen bars, with fast ones four.

## 15. Wheels

![A wheel rolling round in the ring and drawing a star through three hoops](images/wheels.png)

A toothed wheel rolls round in a toothed ring. In the wheel is a hole with a pen in it, and the pen draws
loops, stars and flowers, as with the drawing sets many of us had as children. In the ring lie hoops, and
**every time a pen crosses a hoop, it plays**.

**The teeth make the rhythm.** The ring has 96. A wheel with 32 goes into it three times: three petals in
one lap, and the next lap is the same again. One with 36 needs three laps for its eight petals, one with 35
needs 35 laps for 96. The page *Pens* says for every wheel how many beats go by until its figure closes.
Two pens whose figures are not the same length move against each other until both are back at the top.

**The bigger a hoop, the lower it is.** It has several notes, which are written in it: down at its lowest
place it plays the first of them, up at its highest the last. **The faster a pen is, the louder it plays**:
slow and soft at the tips of the petals, fast and loud on the way through.

A hoop is a string: the pen that catches it draws it out, and at the next line of the grid it lets go.
That is when you hear it.

**With the mouse**, also while nothing plays:

- **Click a hoop** to play it, higher up for a higher note. A right-click does the same.
- **Drag in free space** to draw a hoop. With *Shift* you can do that inside another one, too.
- **Drag a hoop** to move it, its edge to make it bigger or smaller, and the four handles of the selected
  one to turn it into an ellipse. The handle on a stalk tilts it. The arrow keys move it, *Delete* removes it.
- **Scroll on a hoop** for its size, and with that its notes. Scroll anywhere else for faster or slower
  wheels.

There can be ten hoops, and they may overlap.

**Pens:** up to four, each with a wheel of its own. Drag the pen on the wheel at the top of the page to
another hole: far out it draws points, near the middle something close to a circle.

- **Wheel** — how many teeth it has.
- **Distance** and **Angle** — where the hole is. The angle turns the figure, and with it the rhythm
  against the hoops. Two pens in the same wheel at opposite angles take turns.
- **Plays the hoops** — off, it goes through them in silence.
- **Plays ink** — a pen can play lines, too: *Its own lines*, whenever it crosses what it has drawn itself,
  or *Every line* on the paper. A figure begins with a few notes and gets denser the more there is to
  cross. Then it closes, the paper is clean, and it begins again.
- **Octaves** and **Channel** — for everything this pen plays.

A wheel can have so few petals that its pen never crosses its own line. The page says so if that is what it
is to play.

**The selected hoop**, on the page *Hoops*:

- **Width**, **Height** and **Tilt**.
- **Notes** — how many notes of the tuning there are from its lowest place to its highest. With one, it
  is a bell.
- **Plays** — pens *Coming in*, *Going out*, or *Both ways*.
- **Channel** — a MIDI channel of its own, or that of the pen.

**Time**, on the same page:

- **Once round the ring** — how long a lap takes, from 1 beat to 32.
- **Ink lasts** — *Until it closes*, or only some laps: then lines dry one after the other, and long figures
  do not get too dense.
- **Ink notes** — where a line has to be crossed for a higher note: *From the middle out* or *From the
  bottom up*. A figure crosses itself at only a few distances from the middle, but at many heights, so the
  second one has more notes.
- **Quantize** and **Grid** — where notes are heard. At 0 % a hoop sounds as soon as it is touched.

*New figure* rolls the dice for the wheels and holes of the pens that are on, *New hoops* for the hoops.
*Add a hoop* puts another one in, and *Clear* takes them all out.

The same place in the song always plays the same, however you get there. With *Restart* the wheels begin at
the top of the ring on clean paper with every start, or with every key you hold.

## 16. MIDI recording

*Record MIDI* records what Harpulse plays while it plays. Press it again to
stop. Then drag *Drag MIDI* onto a track or into a folder, or save the file with
the button beside it. The recording starts on a bar line of the song, so it lands
where it was played.

## 17. Presets

![The preset browser](images/presets.png)

**Init**, in the bar at the top and at the head of the preset list, starts from scratch: everything is
as in a new Harpulse, with a single pattern, no notes that call patterns, and the harp. Your colours
and learned MIDI controllers stay, and so does what you set for the dice. The arrow beside *Init* only
resets the pattern that plays and stays in its mode. *Undo* takes either of them back.

A click on the name opens the browser; a click on a preset loads it. Search looks
at names, authors and descriptions; *Harp*, *Rain*, *Snow*, *Life*, *Bowls*, *Shapes* and *Wheels* show the presets of one mode. A
preset switches to its own. Presets of your own can be renamed,
duplicated, exported and removed; removed ones move to a folder `.removed` inside
the preset folder, and nothing is deleted.

The preset folder is `~/.local/share/Harpulse/Presets` until you choose another
in the settings. Presets are text files ending in `.harpulse`.

{{PRESET_LIBRARY}}

## 18. Colours and the harp alone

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

The eye hides everything but the harp, the rain, the snow, the board or the pools, which can still be played. The drop in the
corner brings the colours, and with them the eye, back.

![Only the harp](images/focus.png)

## 19. MIDI controllers

This chapter is about the CLAP and the Audio Unit; the VST3 gets no controllers.

Right-click a value, choose *Learn a MIDI controller*, and move the controller. A
small dot marks rows that have one. Controllers that are not bound to anything
pass through to the instrument, as do pitch bend and pressure. *Bypass*, beside
the name, passes everything through and plays nothing.

## 20. Parameters

These are the parameters the host sees and can automate.

{{PARAMETER_REFERENCE}}

## 21. Licence

Harpulse is free software under the GNU General Public License, version 3 or
later. It is built on the AURA framework by LX Audiolabs, with the user interface
in Slint and the typeface Alegreya Sans by Huerta Tipográfica (SIL Open Font
License).
