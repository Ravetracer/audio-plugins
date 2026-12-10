---
accent: #50C3C7
tagline: ZynAddSubFX, rebuilt in Rust, with the Zyn-Fusion interface
subtitle: CLAP and VST3 instrument for Linux and Windows
---

# {{PLUGIN}} — manual

*A port of the ZynAddSubFX synthesizer to Rust: three synthesis engines,
sixteen parts, ten effect types and Zyn's instrument bank, in a plugin.
Linux and Windows; CLAP and VST3.*

Version {{VERSION}}

---

[TOC]

## 1. What it is

Ferrozyn is ZynAddSubFX 3.0.7, ported module by module from C++ to Rust and
built as a CLAP and VST3 instrument. It is not a synthesizer inspired by
ZynAddSubFX: the engine does what the original does, and every part of it
was compared with renders of the original program while it was written.
An instrument or project made for ZynAddSubFX loads in Ferrozyn and sounds
the same, and what Ferrozyn saves opens in ZynAddSubFX.

The editor recreates Zyn-Fusion, ZynAddSubFX's modern interface, screen by
screen. Anyone who knows Zyn-Fusion will find every control where they
expect it; this manual is a tour of those screens for everyone else, and
an account of the few places where Ferrozyn behaves differently.

What there is:

- **ADDsynth**: up to eight voices per instrument, each with its own
  oscillator, unison, filter, envelopes and LFOs, and modulation between
  them (frequency, phase, ring, pulse and mix).
- **SUBsynth**: noise through a band-pass filter per harmonic, for choirs,
  breath, bells and anything airy.
- **PADsynth**: wavetables computed from a harmonic profile, for the wide,
  shimmering pads ZynAddSubFX is known for.
- **Sixteen parts**, one per MIDI channel by default, each an instrument of
  up to sixteen kit items, every item able to use all three engines at once.
- **Effects**: reverb, echo, chorus, phaser, alienwah, distortion, EQ,
  dynamic filter, and Zyn's reverse delay and sympathetic resonance; four
  system effects as sends, eight insertion effects, and three per part.
- **ZynAddSubFX's instrument bank**, about 1300 instruments in 32 banks,
  shipped with the plugin.

## 2. Getting started

### Installing

There is one archive per system: `Ferrozyn-{{VERSION}}-Linux.zip`,
`-Windows.zip` and `-macOS.zip`. Each holds the CLAP and the VST3. They are
the same plugin; install the format your host prefers, or both.

| | CLAP | VST3 |
|---|---|---|
| Linux | the `Ferrozyn` folder into `~/.clap/` | `Ferrozyn.vst3` into `~/.vst3/` |
| Windows | the `Ferrozyn` folder into `C:\Program Files\Common Files\CLAP\` | `Ferrozyn.vst3` into `C:\Program Files\Common Files\VST3\` |
| macOS | `Ferrozyn.clap` into `~/Library/Audio/Plug-Ins/CLAP/` | `Ferrozyn.vst3` into `~/Library/Audio/Plug-Ins/VST3/` |

Copy each folder whole. The `banks` folder inside it (inside
`Contents/Resources/` for the VST3 and for the macOS bundles) is the
instrument bank, and the plugin looks for it beside itself.

macOS: Ferrozyn is not notarized by Apple, so clear the quarantine flag once
in Terminal, or the DAW will not load it:

```
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/Ferrozyn.clap
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/VST3/Ferrozyn.vst3
```

The editor draws with the graphics card (wgpu): it needs Vulkan or OpenGL on
Linux, under X11, DirectX 12 or Vulkan on Windows, and Metal on macOS.

### Playing the first sound

Ferrozyn opens with the default instrument on part 1, a plain ADDsynth
sound, and every part listens to its own MIDI channel: part 1 to channel 1,
part 2 to channel 2 and so on. To play something from the bank, open the
**browser** (section 10), pick a bank and click an instrument; it loads
into the part shown. A bank select and program change from the host
does the same (section 12).

The keyboard at the bottom of the window plays the part shown, with the
velocity set by the knobs beside it.

### Where Ferrozyn keeps its files

Ferrozyn writes nothing on its own. The project lives in the host's
project; instruments and projects you save go where you choose in the file
selector.

It reads instruments from these bank folders:

- `banks` beside the plugin (the bank that came with it),
- `~/.local/share/Ferrozyn/banks/` on Linux, `%APPDATA%\Ferrozyn\banks\` on
  Windows: put banks of your own here, one folder per bank,
- the bank folders of an installed ZynAddSubFX, as listed in its
  `~/.zynaddsubfxXML.cfg`.

A bank is a folder of `.xiz` files named `NNNN-Name.xiz`, the number being
the slot (1 to 160) a program change selects. That is ZynAddSubFX's own
layout, so banks can be shared between the two.

### Projects and ZynAddSubFX

The plugin's state is a ZynAddSubFX project (`.xmz`), with the values of
the sixteen automation slots in front of it. **FILE > Save Master** writes
the project as a file that ZynAddSubFX opens; **FILE > Load Master** reads
one written by ZynAddSubFX or by Zyn-Fusion's plugin. The project XML that
Ferrozyn saves is the same, value for value, as what ZynAddSubFX 3.0.7
saves.

## 3. The window

![The window, on ADDsynth's global page](images/add-global.png)

The window is in three parts.

**The header** holds the FILE menu (load and save instruments, projects,
scales and MIDI bindings; clear the project or the instrument), **MIDI** and
**LEARN** for MIDI learn (section 11), the status line, **FINE**, the
master **VOLUME** and **KEY SHIFT**, a level meter and the **panic** button
(the triangle), which stops every note. The stop, pause and play buttons
belong to ZynAddSubFX's recorder, which the plugin does not have. The logo
opens the about page and then the settings.

**The status line** names whatever is under the pointer, with its value
while you drag it. Its second line shows messages, such as a parse error in
a tuning.

**The sidebar** on the left picks what the main area shows:

- **PART SETTINGS** and the sixteen part buttons under it choose the part.
- **BROWSER**, **MIXER**, **KITS**, **MACRO LEARN** and **EFFECTS** open
  those screens.
- The kit item buttons (1 to 16) choose the kit item shown.
- **ADD**, **SUB** and **PAD** open the three synthesis engines of that kit
  item; the power button beside each switches the engine on or off.

**The footer** is a keyboard that plays the part shown, with knobs for its
velocity, a velocity randomness, an octave shift, and a MIDI controller to
send (choose the controller from the list, set its value with **C.VAL**).

### Working with the controls

| Do this | to |
|---|---|
| drag up or down | turn a knob or move a slider |
| hold **FINE** (or switch it on) and drag | move in small steps |
| turn the mouse wheel | step a knob |
| double-click | reset to the default |
| middle-click | set a knob to its centre |
| Ctrl+click | bind the control to a MIDI controller (section 11) |
| click a dropdown | pick from its list |

Graphs can be edited directly: envelope points are dragged (**ADD** and
**DELETE** add or remove one, **FREE** turns on freely drawn envelopes),
harmonics are set by dragging their bars, and double-clicking a bar resets
it.

**C** and **P** beside a group copy its settings and paste them into another
group of the same kind: an envelope into another envelope, an LFO into
another LFO, a filter, an effect, a whole voice or a whole SUBsynth. The
clipboard lasts as long as the window is open.

## 4. Parts and kits

![Part settings](images/part-settings.png)

**Part settings** has the part's name, volume, pan, key range, velocity
sensing, MIDI channel, poly or mono/legato mode and voice limit; how it
reacts to MIDI controllers (mod wheel depth, filter cutoff and Q, bandwidth,
pitch bend range, pan, expression, volume and sustain); portamento; and the
part's microtonal scale (section 13).

![Kits](images/kits.png)

**Kits** turns the instrument into a kit. With **NO KITS** only item 1
plays. **MULTI-KIT** plays every enabled item whose key range holds the
note, so items can be split or layered across the keyboard; **SINGLE-KIT**
plays only the first such item. Each row has the item's name, its key
range (**Mn**, **Mx** and **R** take the last note played as the lower or
upper limit, or reset the range), the power and **EDIT** buttons of its
three engines and the part effect it is routed to. **DRUM MODE** turns
pitch off: every key plays its item at a fixed pitch.

## 5. ADDsynth

ADDsynth builds a sound from up to eight voices. Each voice is an oscillator
with its own pitch, unison, filter, envelopes and LFOs; voices can modulate
each other. The tabs across the top are the global page, the voice page,
the voice's oscillator and its modulator's oscillator, the modulation
page, the voice list and the resonance. **VCE**, with **+** and **-**,
chooses the voice shown, and its power button switches the voice on.

Global (shown in section 3): the amplitude, frequency and filter pages of
the whole instrument (the tabs at the bottom), each with its envelope and
LFO, plus the panning, stereo spread, velocity sensing and punch.

![The oscillator editor](images/add-oscillator.png)

**The oscillator** is ZynAddSubFX's OscilGen: a base function (sine,
triangle, pulse, saw, power, Gauss, and more), shaped, waveshaped and
filtered, then given harmonics. The bars under the graphs are the
magnitude and phase of each harmonic. The left graph is the base waveform,
the right the full oscillator that plays. **AS BASE** makes the current
oscillator the base function; **TO SINE** turns it into harmonics of sines;
**CLEAR ALL** resets it.

**The voice page** has the voice's own amplitude, frequency (detune,
octave, fixed frequency), unison (number of voices, spread, vibrato) and
filter, each with optional envelopes and LFOs. **The modulation page**
chooses how the voice is modulated (mix, ring, phase, frequency or pulse
modulation, or none) and by what: its own modulator oscillator, or another voice. **The voice list**
shows all eight voices at once, for quick mixing. **Resonance** draws a
spectral envelope over the whole instrument.

**OSCILLOSCOPE**, at the top right, shows the sound of the voice or
instrument shown while it plays.

## 6. SUBsynth

![SUBsynth's harmonics](images/sub.png)

SUBsynth sends noise through a band-pass filter at every harmonic. The bars
on the **HARMONIC** page set each harmonic's level (top row) and bandwidth
(bottom row); the graph above is the resulting spectrum. **STAGES** sets
how many filters are in series per harmonic, and the spread type and its
parameters move the harmonics away from exact multiples. **GLOBAL** has
the amplitude, frequency and filter with their envelopes; **BANDWIDTH**
the bandwidth envelope and scaling.

## 7. PADsynth

![PADsynth's oscillator](images/pad.png)

PADsynth computes wavetables: it takes an oscillator's harmonics, spreads
each into a band of a given width and profile, and renders the result into
long, seamless samples. The **HARMONIC STRUCTURE** page sets the profile of
one harmonic, its bandwidth and how the bands spread; **OSCILLATOR** is the
same oscillator editor as ADDsynth's; **ENVELOPES & LFOS** and
**RESONANCE** are as elsewhere.

After a change on the first two pages the wavetables have to be computed
again, which takes a moment: **APPLY** lights up, and clicking it computes
them in the background. Notes that are playing carry on with the old
tables until the new ones are ready.

## 8. Envelopes, LFOs and filters

These groups appear on every engine's pages and work alike everywhere.

- **Envelopes** have attack, decay, sustain and release, or, with **FREE**,
  any number of points dragged on the graph; one point is the sustain point.
  **LIN**/**LOG** choose how amplitude envelopes are scaled, **REPEAT** loops
  the envelope.
- **LFOs** have a frequency (or **SYNC** to the host's tempo), depth, start
  phase, a delay, fade in and out, randomness of amplitude and frequency,
  and a shape.
- **Filters** come in three classes: analog (low-pass, high-pass,
  band-pass, notch, peak and shelves, one or more stages), state-variable,
  and **formant**, which imitates the vowels of a voice. The graph shows the
  response. A formant filter has a page of its own: up to six vowels, each
  with up to twelve formants (frequency, amplitude and Q), and a sequence
  in which the vowels are morphed as the filter's frequency moves.

## 9. Effects

![The effects screen](images/effects.png)

**SYSTEM** effects are sends shared by all parts: four slots, each with a
send level from every part (the grid at the bottom) and from the previous
system effects. **INSERTION** effects are inserted into one part, or into
the master output, eight slots in all. **PART INSERTION** shows the three
effects of the part shown, which its kit items route into.

Choose the type of a slot from its list, then the preset from the list in
the effect's panel, and adjust from there. Every effect type has the
parameters of ZynAddSubFX's: the dynamic filter, for instance, carries a
full filter with its formant editor.

## 10. The browser

![The browser](images/browser.png)

The browser lists the banks and their instruments. **SEARCH** filters by
name; **TYPE** and **TAG** filter by the category and tags stored in each
instrument. Click an instrument in the **PRESET** column to load it into
the part shown; its name, author and comments appear on the right.

**WRITE** turns the preset column into a list of slots, to save the part's
instrument into a bank. **OVERWRITE** saves back into the file the
instrument was loaded from. **RESCAN** reads the bank folders again, for
banks added while the window was open.

## 11. Automation and MIDI learn

![Macro learn](images/macro-learn.png)

A host sees sixteen parameters, **Slot 1** to **Slot 16**. Each slot drives
up to four of Ferrozyn's parameters, each through its own **GAIN** and
**OFFSET** (the graphs show the mapping), so one slot can move several
controls in different directions. A slot can also listen to a MIDI
controller or NRPN of its own.

To bind a control:

- Hold **Ctrl** and click a knob, slider or button, or click **LEARN** and
  then the control. It goes into a free slot. Then move a MIDI controller
  to bind the slot to it as well, or automate the slot from the host.
- On the **MACRO LEARN** screen, with **MACRO LEARN** switched on, the next
  control clicked is added to the active slot, for a macro that moves
  several parameters at once.

The X beside a slot clears it. The bindings are part of the project, and
FILE > Save MIDI bindings saves them alone (`.xlz`).

## 12. MIDI

- Each part listens to one channel (part settings); several parts on the
  same channel play together, which layers instruments.
- **Bank select** (CC 0, and CC 32) chooses a bank, a **program change**
  loads the instrument in that slot into every part on the channel. A
  program change to an empty slot leaves the part as it is.
- The controllers a part reacts to are set in part settings: mod wheel,
  expression, volume, pan, sustain, portamento, filter cutoff and
  Q, bandwidth, modulation amplitude and the resonance controllers, and
  pitch bend.
- Polyphonic aftertouch and the controllers bound to slots (section 11) are
  handled too. CC 120 and 123 stop the sound and the notes.

## 13. Microtonal tuning

The scale settings on the part settings screen tune the instrument. With
**ENABLE** on, the **TUNINGS** field holds one interval per line, in cents
(`701.955`) or as a ratio (`3/2`), and **KEY MAPPING** maps MIDI keys onto
scale degrees. **IMPORT .SCL** and **IMPORT .KBM** read Scala files;
**REF FREQ** and its note set the tuning's reference, **CENTER** the key
the mapping is centred on, **SHIFT** moves the scale. A line that cannot
be read is reported on the status line. FILE > Save Scale writes the
whole setting as a `.xsz`.

## 14. Differences from ZynAddSubFX

The engine follows ZynAddSubFX; these differences are all in the plugin
and its editor.

- A program change to an empty bank slot leaves the part alone; ZynAddSubFX
  resets it to the default instrument.
- The oscilloscope shows the part and kit item on screen; Zyn-Fusion's
  always shows part 1, kit item 1.
- The browser's type, tag and author filters work; in Zyn-Fusion they find
  nothing.
- Ferrozyn reads and writes no ZynAddSubFX configuration file. The settings
  page applies for the session: the compression level and "XML full save"
  apply to saving files, and the standalone program's settings (swap
  stereo, the output compressor) are not there. Favourites last for the
  session too.
- The recorder is not there, and Zyn-Fusion's own MIDI learn view is not
  built (Zyn-Fusion never opens it either); learning works as in
  section 11.
- **Clear instrument** resets the part's instrument, as ZynAddSubFX's older
  interface did.

How close the sound is: the instruments of the bank and ZynAddSubFX's
example projects were rendered by both programs and compared. Most agree to
within a hundred decibels or more; the rest differ where two FFT libraries
round differently, far below hearing. The Linux and Windows builds differ
from each other by rounding as well.

## 15. Credits and licence

Ferrozyn is free software under the GNU General Public License, version 3
or later. It is a port of ZynAddSubFX by Nasca Octavian Paul, Mark McCurry
and the ZynAddSubFX contributors, and its editor follows Zyn-Fusion's
interface by Mark McCurry. The instrument bank is ZynAddSubFX's, by its
authors; each bank folder carries its notes and licence. Ferrozyn is not
affiliated with the ZynAddSubFX project.

## Appendix A. Host parameters

{{PARAMETER_SUMMARY}}

## Appendix B. The instrument bank

{{PRESET_LIBRARY}}
