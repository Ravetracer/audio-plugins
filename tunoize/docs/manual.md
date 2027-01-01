---
accent: #C8A25C
tagline: An old radio for your track
subtitle: CLAP, VST3 and AU effect for Linux, Windows and macOS
---

# {{PLUGIN}} — manual

*A radio tuner as an effect. Linux, Windows and macOS; CLAP and VST3, and an Audio Unit on macOS.*

Version {{VERSION}}

---

[TOC]

## 1. What it is

![The window: the dial with its stations, and the radio's controls below.](images/window.png)

Put Tunoize on a track or on the master. The track is now on the air. Where the
needle stands on a **station** you hear it; between the stations you hear what
else a radio picks up: static, whistles, Morse, data streams, buzzing, pops.

To hear it at once: press play, and drag the needle slowly across the dial.

## 2. The dial

**Tuning.** Drag anywhere on the scales, turn the big knob, or use the wheel.
Double-click the knob to type a frequency. Automate **Tune** to scrub in time
with the song. **Flywheel** gives the knob weight, so the needle glides after it.

**The bright strip is the mask.** Where it is bright and tall, the track comes
through; where it is dark, it does not. Everything between is a fade.

| To | do this |
|---|---|
| move a station | drag it sideways |
| make it fainter | drag it down; all the way down removes it |
| make it wider or narrower | drag its edge, or use the wheel |
| add one | double-click an empty place (eight at most) |
| type exact values, tune to it, remove it | right-click it |

**Selectivity** sets the edges of all stations: a long fade, or a sudden step.

**The small signs under the mask** show who else is there: dots and dashes for
Morse, blocks for data, a V for a whistle, a zigzag for a buzz. **Ether** is the
number that places them. Click it for another night, drag it to choose one,
right-click to type one.

**The magic eye** closes as the track comes through.

## 3. The bands

| | |
|---|---|
| **AM** | Dull and warm. Whistles sweep down and up beside a station, and the noise swells back slowly when you leave it. |
| **SW** | Short wave. Dark, rolling static, and a hollow sound that comes and goes with Fading. |
| **FM** | Wide and clean on a station, a wall of hiss beside it, spitting at the edge. |
| **Digital** | There or not. At the edge of a station the track stutters, freezes and falls apart. |

## 4. Scan

The radio can turn its own dial.

| | |
|---|---|
| **Sweep** | through the range, then again from the start |
| **Back & Forth** | to and fro |
| **Wander** | aimlessly |
| **Seek** | rests on a station, then rushes to the next |

**Scan Sync** sets how long a scan takes in the song's time; on *Free*, **Time**
does. **Range** is how much of the dial is covered, around the place Tune is set to.

## 5. The noises

Each has its own level; at 0 % it is gone.

**Static** is the noise between the stations. **Crackle** is pops and lightning.
**Whistle**, **Morse**, **Data** and **Buzz** are the transmitters of the ether.
**Hum** comes from the set itself and is there everywhere. **Dial** is the
scratching of the contacts while the needle moves, and the clunk of the band keys.

**Interference** lets noise through under a tuned station. **Fading** makes the
reception come and go. **Noise When Stopped** off keeps the radio silent while
the song stands still.

## 6. Mix and sound

**Mix** goes from the untouched track (0 %) to the radio (100 %). At 0 % the
track passes unchanged. The classic move: start between the stations, find the
song, then fade Mix to 0 %, and the real track has arrived.

**Music** is how loud the track is broadcast against the noise; **Radio** is the
volume of the whole radio. **Bandwidth** lets more or less treble through,
**Drive** pushes the amplifier, **Speaker** chooses the cabinet, and **Stereo**
opens a mono radio up to the track's own width.

## 7. Working the window

Drag a knob up or down; hold Shift for fine steps. Double-click to type a value,
Ctrl-click to reset (Command-click on a Mac). The line at the bottom explains what the mouse is over.
**Save** keeps the radio as a preset of your own; *Folder/Name* puts it in a folder.

## 8. Factory presets

{{PRESET_LIBRARY}}

## 9. Parameters

The switches, the menus and Ether can be automated but not modulated.

{{PARAMETER_REFERENCE}}
