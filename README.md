# Audio Plugins

A collection of native **CLAP** audio plugins for Linux.

Unlike a suite, these share no theme. Each plugin is whatever it needs to be —
a machine model, a utility, an effect, an experiment. What they have in common
is the foundation they are built on: one parameter model, one preset format and
one window, in `shared/`.

Vibe coded with Claude.

## The plugins

| Plugin | Version | Platforms | Formats | What it is |
|--------|---------|-----------|---------|------------|
| **[SäureKiste](saeure-kiste/)** | 0.19.1 | Linux, Windows, macOS, web | CLAP, VST3, AU (macOS), WCLAP | a monophonic acid bass synthesiser modelled on the Roland TB-303's main board, from the February 1982 service notes, with Robin Whittle's Devil Fish modification |
| **[RumpelKiste](rumpel-kiste/)** | 0.4.0 | Linux, Windows, macOS, web | CLAP, VST3, AU (macOS), WCLAP | a rhythm composer modelled on the Roland TR-909's voicing board, from the June 1984 service notes, with a 64-pattern step sequencer and a drive bus |
| **[Aurum](aurum/)** | 0.5.0 | Linux, Windows, macOS, web | CLAP, VST3, AU (macOS), WCLAP | an algorithmic reverb with three engines (feedback delay network, allpass ring, plate), a per-frequency decay contour and a tone EQ; built on its own DSP and window rather than `shared/` |
| **[Substrike](substrike/)** | 1.3.0 | Linux, Windows, macOS, web | CLAP, VST3, AU (macOS), WCLAP | a layered kick drum designer for every style, from ambient to hardcore: eight synthesised layers (body, click, noise, resonator, and bus lanes for rumble) with per-lane outputs, effect chains with reverb, delays and drive, a transient guard, a modulation matrix with LFOs, envelopes and macros, 117 factory presets with a browser, breakpoint curves and an editor with hit export by drag and drop; built on its own code rather than `shared/` |
| **[Shapeau](shapeau/)** | 0.6.1 | Linux, Windows, macOS, web | CLAP, VST3, AU (macOS), WCLAP | a multiband drawing rack: a chain of effects (volume, filter, drive, crush, time, width, pan) in any order, each driven by a shape drawn per frequency band, locked to the beat or restarted by a MIDI note or a hit in the sidechain, with the audio and the sidechain drawn behind the shape as it plays |
| **[ReSIDent](resident/)** (formerly SidMidi) | 1.2.1 | Linux, Windows, macOS, web | CLAP, VST3, AU (macOS), WCLAP | a Commodore 64 that runs the original C64 MIDI programs (Cynthcart, Station64, SID-Wizard, SID Synth …): DAW notes go in through an emulated MIDI cartridge, up to eight SID chips (6581/8580 revisions, on reSIDfp or a light engine for slower computers) play out, the C64's screen and keyboard are in the window; GPL, unlike the rest of the repository |
| **[Ferrozyn](ferrozyn/)** | 0.9.0 | Linux, Windows, macOS | CLAP, VST3 | ZynAddSubFX 3.0.7 ported to Rust with the Zyn-Fusion interface: sound and presets compatible with the original (`.xiz` instruments, `.xmz` projects, banks, program change, the sixteen automation slots), with ZynAddSubFX's instrument bank of about 1300 instruments; GPL |
| **[Harpulse](harpulse/)** | 0.12.0 | Linux, Windows, macOS | CLAP, VST3, AU (macOS) | a MIDI generator played as a harp: a bead climbs every string, and each fret it passes plucks the string; leaning, swinging and drifting the row of beads turns a chord into a run and a run into a polyrhythm, in 64 tunings and 60 scales, with MIDI recording; or as rain, where drops fall on strings and bounce from one to the next; or as snow, where flakes play as they land and a plough plays the hills away; or as the Game of Life on a board where every row is a note; or as bowls that float on pools and clink when they meet; or as shapes that drift through zones and play with every corner; or as wheels that roll round in a ring and draw, and whose pens play the hoops and lines they cross; with sixteen patterns called by MIDI notes; GPL |
| **[Tunoize](tunoize/)** | 0.1.0 | Linux, Windows, macOS | CLAP, VST3, AU (macOS) | a radio tuner as an insert effect: the track is heard where the needle stands on a station, and between the stations static, whistles, Morse, data streams and buzzing, on AM, short wave, FM or digital; the stations are a mask drawn on the dial, and the radio can tune itself in time with the song |

## Build

Each plugin builds and installs from its own folder:

```sh
cd saeure-kiste
./install.sh          # configure, build, self-test, install to ~/.clap
```

The build needs a CLAP SDK checkout beside the plugins. It is third-party code
and is gitignored, so fetch it once:

```sh
mkdir -p CLAP && git -C CLAP clone https://github.com/free-audio/clap.git
```

The plugin window needs X11 and Cairo. On Debian or Ubuntu:

```sh
sudo apt install build-essential cmake ninja-build libx11-dev libcairo2-dev
```

### Or in a container

`devbox.sh` runs any command inside a Docker image that holds the whole
toolchain -- the Linux and Windows compilers, wine for the Windows self-tests,
Xvfb for the GUI tools, wkhtmltopdf for the manuals -- so a machine needs
nothing but Docker:

```sh
./devbox.sh                          # a shell in the container
./devbox.sh ./release.sh 0.19.0      # any command, from the current folder
```

The repository is mounted at its own path and the command runs as you, so
build trees work from both sides. The container's home is thrown away on exit,
which keeps wine prefixes and plugin settings out of your real one.

## Layout

```
audio-plugins/
├── shared/            the PluginCore library every plugin is built on
├── saeure-kiste/     SaeureKiste
├── rumpel-kiste/     RumpelKiste
├── aurum/            Aurum
├── substrike/        Substrike
├── shapeau/          Shapeau
├── resident/         ReSIDent (GPL-2.0-or-later)
├── ferrozyn/         Ferrozyn (GPL-3.0-or-later, Rust)
├── harpulse/         Harpulse (GPL-3.0-or-later, Rust)
├── tunoize/          Tunoize
├── release.sh         builds every plugin and packs the archives
├── setup-winbuild.sh  one-time Windows cross-build setup
├── devbox.sh          the build container; devbox/Dockerfile is its image
├── verdalis/          the Verdalis suite (its own README and build)
├── website/           the website
└── CLAP/              CLAP SDK checkouts — gitignored, fetched locally
```

## Windows and VST3

Every plugin builds for Linux and Windows, as CLAP and as VST3, and
`./release.sh <version>` packs them, one archive per plugin and system. Windows is cross-compiled with
mingw-w64 against a Cairo built once by `./setup-winbuild.sh`, and the Windows
self-tests run under wine -- both work inside `devbox.sh`. The Windows builds
have been tested under wine only. Ferrozyn and Harpulse, in Rust, have build
containers and release scripts of their own.

## Verdalis

The [Verdalis](verdalis/) suite -- eleven instruments that synthesise the
weather, nature and production effects, with nothing sampled -- lives in
[`verdalis/`](verdalis/), with its own README, build, rules and releases (tagged
`verdalis-v<version>`). It was a repository of its own,
[Ravetracer/Verdalis](https://github.com/Ravetracer/Verdalis), until version
0.32.0; its full history was merged in here.

The two share ancestry in one place: this repository's `shared/` began as a copy
of Verdalis's, renamed from the `verdalis` namespace to `plugincore`. They are
independent copies now and will drift apart.

## Website

[`website/`](website/) is the source of
[verdalis.ravetracer.de](https://verdalis.ravetracer.de/), which presents every
plugin in this repository; see its README.

## Licence

MIT — see [LICENSE](LICENSE).

SäureKiste is not affiliated with or endorsed by Roland Corporation. *TB-303*
is their trademark and is used only to name what was modelled. The same goes for
RumpelKiste and *TR-909*.
