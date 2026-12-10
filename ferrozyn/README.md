# Ferrozyn

*ZynAddSubFX, rebuilt in Rust, with the Zyn-Fusion interface.*

Ferrozyn is a port of the [ZynAddSubFX](https://zynaddsubfx.sourceforge.io/)
3.0.7 synthesizer to Rust, as a CLAP and VST3 instrument. The engine is
ported module by module and checked against the original C++ build, so an
instrument made for ZynAddSubFX loads and sounds the same: the ~1300
instruments of Zyn's bank, your own `.xiz` instruments and `.xmz` projects.
The editor recreates the screens of Zyn-Fusion, ZynAddSubFX's interface.

**Status: 0.9.0**, the first public release. Linux and Windows, CLAP and
VST3. Everything ZynAddSubFX makes sound with is there, and the editor has
every Zyn-Fusion screen; what has not happened yet is playing it in many
DAWs, which is what 0.9 is for. macOS is built by a GitHub workflow and has
not been tested on a Mac. The manual is `docs/manual.md` (the PDF ships in
the release archive); the plan, the phases and the detailed status are in
[docs/PLAN.md](docs/PLAN.md).

## What is in it

- **Three synthesis engines**, as in Zyn: ADDsynth (up to eight voices with
  oscillators, unison, FM/PM/ring modulation, per-voice filters, envelopes
  and LFOs), SUBsynth (band-pass filtered noise per harmonic) and PADsynth
  (wavetables built from a harmonic profile, generated in the background).
- **Sixteen parts** on the sixteen MIDI channels, each with up to sixteen
  kit items, three insertion effects per part, eight insertion and four
  system effects in the master; all ten of Zyn's effect types.
- **Zyn's file formats**: the plugin state is a `.xmz` project, so a project
  saved by Ferrozyn opens in ZynAddSubFX and the other way round.
  Instruments (`.xiz`), microtonal scales (`.xsz`, `.scl`, `.kbm`) and MIDI
  bindings (`.xlz`) load and save from the FILE menu.
- **The instrument bank**: the release archive carries Zyn's banks beside
  the plugin. Bank select (CC 0/32) and program change load instruments as
  Zyn does; the browser searches by name, type and author.
- **Sixteen automation slots** for the host, as Zyn-Fusion's plugin has:
  each slot drives up to four parameters, bound by MIDI learn or the macro
  learn screen, with a MIDI controller or NRPN of its own.
- **The Zyn-Fusion editor**: every synth screen with its envelope, LFO,
  filter, formant, harmonic and oscilloscope views, kits, mixer with meters,
  effects, the browser, macro learn and the part settings with microtonal
  tunings.

How close the sound is: whole instruments of Zyn's bank and Zyn's 42
example projects are compared with renders of the C++ build. Most agree
within -100 dB, the rest within the level where two FFT libraries round
differently (Zyn uses FFTW, Ferrozyn rustfft); the worst cases were
listened to and judged inaudible. Windows and Linux builds differ from each
other by rounding as well.

## Installing

Download the archive for your system (`Ferrozyn-<version>-Linux.zip`,
`-Windows.zip` or `-macOS.zip`), unpack it and copy:

| | CLAP | VST3 |
|---|---|---|
| Linux | the `Ferrozyn` folder into `~/.clap/` | `Ferrozyn.vst3` into `~/.vst3/` |
| Windows | the `Ferrozyn` folder into `C:\Program Files\Common Files\CLAP\` | `Ferrozyn.vst3` into `C:\Program Files\Common Files\VST3\` |
| macOS | `Ferrozyn.clap` into `~/Library/Audio/Plug-Ins/CLAP/` | `Ferrozyn.vst3` into `~/Library/Audio/Plug-Ins/VST3/` |

On macOS, clear the quarantine flag afterwards (see `INSTALL.txt`).

Keep each folder whole: the `banks` folder beside the plugin is where it
finds its instruments. Banks of your own go into `~/.local/share/Ferrozyn/banks/`
(Linux) or `%APPDATA%\Ferrozyn\banks\` (Windows); an installed ZynAddSubFX's
bank folders (from `~/.zynaddsubfxXML.cfg`) are found too.

The editor needs a GPU with Vulkan, Metal or DirectX 12 (it draws with
wgpu). Linux needs X11.

## Differences from ZynAddSubFX

Deliberate ones, all in the plugin rather than the engine:

- A program change to an empty bank slot leaves the part alone (Zyn resets
  it to the default instrument).
- The oscilloscope follows the part and kit item on screen (Zyn-Fusion's
  always watches part 1, kit item 1).
- The browser's type, author and PADsynth searches work (Zyn's never reads
  an instrument's metadata, so they find nothing there).
- No Zyn configuration file is written; settings changed in the editor last
  for the session. Zyn's standalone-only features (recorder, swap stereo,
  the output compressor) are not there.
- Zyn-Fusion's MIDI learn view is not built (Zyn-Fusion never opens it
  either); MIDI learn works through the macro learn screen and Ctrl+click.

## Building

Everything runs in the build container, `ferrozyn/devbox.sh` (Rust, the
Windows cross-compiler, wine, Xvfb, the libraries):

```sh
./devbox.sh tools/bundle.sh             # build-plugin/Ferrozyn.{clap,vst3}
./devbox.sh tools/bundle.sh --windows   # build-plugin/windows/...
./devbox.sh cargo test --release --workspace
./devbox.sh tools/plugin-selftest.sh    # the plugin as a host sees it
./devbox.sh tools/windows-selftest.sh   # the same for Windows, under wine
./devbox.sh tools/release.sh            # dist/Ferrozyn-<version>-{Linux,Windows}.zip
```

The comparisons with the original need the C++ ZynAddSubFX built from
`_dev_/` (`tools/build-reference.sh`); see `docs/PLAN.md`.

## Licence and credits

Ferrozyn is free software under the **GNU General Public License, version 3
or later** (`LICENSE`, full text in `COPYING`).

It is a port of ZynAddSubFX by Nasca Octavian Paul, Mark McCurry and the
ZynAddSubFX contributors (GPL-2.0-or-later), and its editor follows
Zyn-Fusion's interface (mruby-zest, LGPL-2.1) by Mark McCurry. It is built
on [AURA](https://github.com/LX-Audiolabs/aura) (GPL-3.0-or-later) and
Slint, and carries a patched copy of baseview (MIT/Apache-2.0,
`third_party/`). The instrument banks are ZynAddSubFX's, by their authors;
each bank's notes and licence travel with it in its folder.

Ferrozyn is not affiliated with the ZynAddSubFX project.
