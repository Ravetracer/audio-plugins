<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="_designs/verdalis-logo-horizontal-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="_designs/verdalis-logo-horizontal.svg">
    <img alt="Verdalis" src="_designs/verdalis-logo-horizontal.svg" width="560">
  </picture>
</p>

<p align="center">
  <strong>A suite of native CLAP and VST3 instruments that synthesise the weather —<br>
  and one that synthesises the effects you cut it with.</strong><br>
  Every sound the instruments make is computed at run time.
</p>

---

Verdalis is a family of audio plugins built around a single rule: **nothing is
sampled.** Every sound is generated from noise, oscillators, filters and the
physical statistics of the phenomenon being modelled. No two instances ever
produce the same output.

Most of them model a natural sound source. **WhooshPact does not, and is not
meant to** — it is a production-effects instrument for transitions, impacts and
stings, built to the same synthesis-only rule and sharing the same foundation.
Treat it as an addition to the suite rather than as part of its nature
collection.

Each plugin is a self-contained instrument with its own synthesis engine, its
own factory presets — fitted against real reference recordings — and a
hand-drawn plugin window with no toolkit dependency. Every one ships as both a
**CLAP** and a **VST3**, for Linux, Windows and macOS, and on macOS also as an
**Audio Unit**; every format is the same plugin, built from one implementation,
so they share an engine, a parameter set, a preset library and a window.

Your own presets are filed in **collections**: make, rename and delete them in
the window's browser, pick one from a list when you save, drag a preset from one
to another, and give a preset a description for whoever loads it next. A whole
collection can be written out as a single **preset pack** file to hand to
somebody else, or read one back in. That is the same in every plugin in the
suite.

## The plugins

| Plugin | Simulates | Version |
|--------|-----------|---------|
| **[RainyDay](rainyday/)** — rain, from a single drip to a tropical monsoon | rain | 1.11.0 |
| **[ThunderClap](thunderclap/)** — thunder, from a distant rumble to an overhead strike | thunder | 1.7.0 |
| **[ShoreBreak](shorebreak/)** — ocean surf, from a distant roar to a shore in uproar | ocean waves | 0.4.0 |
| **[SkyHowl](skyhowl/)** — wind, from a soft breath to a howling storm | winds, storms | 0.4.0 |
| **[ChirpParade](chirpparade/)** — birds, from a single chirp to a dawn chorus | bird chirps | 0.9.0 |
| **[RiverFlow](riverflow/)** — running water, from a river's roar to one drop on stone | rivers, streams | 0.5.1 |
| **[CrackleBlaze](crackleblaze/)** — fire, from a cottage hearth to a burning roof | fire | 0.3.0 |
| **[InsectSwarm](insectswarm/)** — insects, from one bee to a hive, and cicadas to crickets | insects | 0.5.0 |
| **[NightLife](nightlife/)** — a night, from one wolf on a ridge to a pond full of frogs | night animals | 0.3.0 |
| **[VerdaliScene](verdaliscene/)** — every nature instrument above at once, layered and mixed into one scene | whole scenes | 0.6.2 |
| **[WhooshPact](whooshpact/)** — transitions and impacts, from a passing whoosh to a cinematic boom | transitions, impacts *(not a natural source)* | 0.4.0 |

Every plugin shares the suite's visual language, its synthesis-only principle,
and a common DSP and GUI foundation.

**RainyDay** — rain, from one drip in an empty room to a monsoon on a tin roof.
Rain on leaves, on a windscreen, down a gutter, smacking off wet pavement at
your feet, or heard as a wall of it from half a mile away. Hold a note and it
keeps falling for as long as you hold it, never repeating, because every drop is
worked out as it lands. 50 parameters, 18 presets, each one fitted against a
real recording of the thing it imitates.

**ThunderClap** — thunder, from a rumble on the horizon to a strike that lands
on top of you. Distance is the main control and it does what distance really
does: the crack goes first, the low end survives, and a far-off bolt arrives
seconds after the flash. 47 parameters, 18 presets, and a window that lights up
with the bolt.

**ShoreBreak** — surf, from a distant roar to a shore in uproar. A wave is built
the way it actually breaks: the crest collapsing into a cloud of bubbles, the
foam it leaves behind, the wash running back down the beach, and single bubbles
popping in it. 52 parameters, 17 presets, and the four kinds of breaker
oceanographers name — which really do sound different, measurably so above
1.5 kHz.

**SkyHowl** — wind, from a breath through a gap to a storm. It is built on the
fact that wind itself is silent: what you hear is whatever it blows past. So the
plugin models the moving air, and the edges, wires and openings it drives — which
is why a howl swoops in pitch with every gust instead of just getting louder.
53 parameters, 23 presets, and rustling foliage as a layer of its own.

**ChirpParade** — birds, from a single chirp to a dawn chorus. A blackbird, a
robin, a nightingale, a cuckoo, a woodpecker drumming on a dead branch. Play a note and
you get one call; hold it and the flock answers itself, each bird with its own
pitch, distance and position. 62 parameters, 20 presets, ten species, and 80
song shapes traced off real recordings and rebuilt from the tracing.

**RiverFlow** — running water, from a river's roar down to one drop falling on
stone. The plugin's odd discovery is that a smooth river really is just noise,
beautifully shaped — so half the work is the shaping, and the other half is the
grain: the stones, the dabbling, the drips off an overhang. Where that grain sits
in the spectrum is what tells a creek picking its way between stones from water
falling off a ledge. 50 parameters, 20 presets, built from 77 recordings.

**CrackleBlaze** — fire, from a cottage hearth to a burning roof. A fire is a
quiet bed with very loud, very short things on top, and the crackles are the
whole character: they never fall into a rhythm, they arrive in twos and threes
inside a hundredth of a second, and they flare and die away over seconds. They
are also dry clicks rather than little bell-like rings, so nothing here is made
to ring. 47 parameters, 18 presets, five fire colours taken from 17 recordings.

**InsectSwarm** — insects, from one bee against a window to a hive you can stand
next to. A wasp crossing the microphone, a mosquito that will not leave, cicadas
in the heat, crickets after dark. Count one insect or sixty: there is no separate
"swarm mode", because a crowd of them genuinely turns into noise on its own, the
way a real hive does. 54 parameters, 16 presets, seven species, all of them
fitted against 67 field recordings. Its cicadas and crickets are a mechanism of
their own, and 0.3.0 rebuilt what a *chorus* of them does in time: real callers
neither share a clock nor keep their own.

**NightLife** — a night: a wolf howling across a valley, an owl in a wood, a fox
screaming in a field, a loon over a lake, a pond full of frogs and a field of
crickets. Four layers, and each is built from a different kind of measurement,
because the things they model are different kinds of thing — a howl is a
frequency contour traced off a real animal, a croak is a pulse train through a
body resonance, and the pond they arrive in keeps time, because a measured frog
chorus is more regular than a random one and not less. 75 parameters, 16
presets, six callers and eight frogs, from 45 field recordings.

**VerdaliScene** — the nine nature instruments in one plugin, layered into a
place: a stream through a summer wood with birds in the canopy, a shore in a
thunderstorm, a fire burning down under the stars. A layer is not an imitation of
its plugin, it is the plugin — its engine, every one of its parameters, its own
preset library and its own panels — so your RainyDay presets load straight into a
rain layer and a layer saves back as a RainyDay preset. Up to four layers of each
kind, a mixer with a channel strip for every one — each layer's own envelope and
filter on it — and an envelope and filter over the whole scene, every envelope
with stages you can bend. Hold a key and the scene fades in, let go and it fades
out; in between it plays by itself: thunder flashes at a realistic random rate
and birds sing when they sing. Every layer, and the scene, has its own reverb
(tails up to two minutes, or frozen), delay (ping-pong, tempo sync, feedback past
100 %), chorus, flanger, phaser, widener and auto-pan, whose tails either ring
on after the scene has faded or fade with it. 19 scenes.

**WhooshPact** — the odd one out, and deliberately so: it models nothing in
nature. Whooshes, impacts, booms, braams, downshifters and stings — the sounds a
trailer or a title sequence needs. Its references are 211 finished production
sounds rather than field recordings, and the one thing they agree on is where
the punch sits in time, which is what the gesture controls are built around.
Every trigger comes out slightly different, which is the reason it exists.
64 parameters, 31 presets, six families.

## Build

Requires a C++17 compiler, CMake ≥ 3.16, and the CLAP headers (see below).
Linux is the primary target; Windows builds are produced by cross-compiling
with mingw-w64. macOS builds (universal, Apple Silicon and Intel) are made by a
GitHub workflow on Apple's hardware, `.github/workflows/verdalis-macos.yml` in
the repository root; on a Mac,
run `shared/cmake/build-macos-cairo.sh macbuild/cairo-macos` once, check out
Apple's [AudioUnitSDK](https://github.com/apple/AudioUnitSDK) into `CLAP/` for
the Audio Unit, and configure a plugin as below.

Verdalis is the `verdalis/` folder of the
[audio-plugins](https://github.com/Ravetracer/audio-plugins) repository:

```sh
git clone https://github.com/Ravetracer/audio-plugins.git
cd audio-plugins/verdalis
```

Then build a single plugin:

```sh
cd rainyday
./install.sh          # configure, build, self-test, install to ~/.clap
```

Or build the whole suite and pack the release archive:

```sh
./release.sh 0.23.0
```

That produces one `.zip`: every plugin, in both formats, for Linux and Windows
together. It is self-contained — the plugins, their presets, every manual as a
PDF, and install instructions for both platforms. Beside it go one `.zip` per
platform, which are what the [GitHub releases](https://github.com/Ravetracer/audio-plugins/releases?q=verdalis-v&expanded=true)
carry. Pass `--tarball` to get a `.tar.gz` alongside each.

## Documentation

Every plugin has a manual: what it models, how the synthesis works, a reference
for every parameter and every factory preset, and notes on using it in a host.
It ships as a PDF in the release archives, and its prose source is
`<plugin>/docs/manual.md`. Build one with:

```sh
shared/tools/make-manual.sh rainyday        # -> dist/manuals/
```

The parameter reference and the preset library are generated from the plugin
itself rather than written by hand, so they cannot drift from the build they
describe.

### SDKs

No SDK is included in this repository — they are third-party code and not ours
to redistribute. Check them out yourself into `CLAP/` beside the plugins, where
the build finds them automatically:

```sh
mkdir -p CLAP && cd CLAP

# required for a CLAP build
git clone https://github.com/free-audio/clap.git

# additionally required for a VST3 build
git clone https://github.com/free-audio/clap-wrapper.git
git clone --branch v3.8.1_build_84 https://github.com/steinbergmedia/vst3sdk.git
cd vst3sdk && git submodule update --init base pluginterfaces public.sdk && cd ..
```

The first repository is all that is required to build a CLAP. `CLAP/` is
gitignored. (In a checkout of the whole repository the SDKs can live in its
root `CLAP/` instead, shared with the other plugins: `ln -s ../CLAP CLAP`
here makes the build find them.) If you keep the CLAP SDK elsewhere, point CMake at it with
`-DCLAP_INCLUDE_DIR=/path/to/clap/include`.

The VST3 and the Audio Unit are produced by the [clap-wrapper](https://github.com/free-audio/clap-wrapper),
which hosts the same plugin behind the VST3 and AU APIs — there is no separate
VST3 or AU codebase. It needs **VST 3.8 or newer**, the first MIT-licensed release of the
SDK; earlier ones are GPLv3 or a proprietary Steinberg agreement. The wrapper
needs one small patch to compile against 3.8, kept in `shared/patches/`.

VST is a trademark of Steinberg Media Technologies GmbH.

## Installing

Prebuilt plugins are on the [releases page](https://github.com/Ravetracer/audio-plugins/releases?q=verdalis-v&expanded=true) (up to 0.32.0 on the [old one](https://github.com/Ravetracer/Verdalis/releases)):
one archive for Linux and one for Windows, each with every plugin as CLAP and
VST3, the presets, the manuals and an `INSTALL.txt`, and one for macOS with
every plugin as CLAP, VST3 and Audio Unit. The macOS plugins are signed ad hoc,
not notarized; its `INSTALL.txt` gives the one Terminal command that lets macOS
load them.

CLAP plugins are loaded from `~/.clap` on Linux and
`%COMMONPROGRAMFILES%\CLAP` on Windows; VST3 bundles from `~/.vst3` and
`%COMMONPROGRAMFILES%\VST3`; on macOS, `~/Library/Audio/Plug-Ins/` holds `CLAP/`,
`VST3/` and `Components/`. Each plugin's `install.sh` installs the CLAP to the
right place by default, and `./install.sh --vst3` installs both. Release
archives ship with the same layout, so copying the folders in by hand works too.

Tested with Bitwig Studio and Reaper.

## How this was built

**These plugins were vibe coded.** The code was written with AI — Claude — doing
most of the typing, working from direction, reference recordings and listening
notes. That is worth saying plainly on the front page rather than leaving anyone
to work it out from the commit history.

It is not a claim that nothing was checked. Each model is fitted against real
reference recordings and the fit is measured: each plugin's `STATUS.md` records
what it was fitted to, which explanations were tested and discarded, and where
the model still falls short. Every build runs a self-test, every VST3 passes
Steinberg's validator, and nothing is accepted until it has been listened to
against the reference it imitates — a number agreeing with a number proves
nothing about how something sounds.

It is also free software given away as-is, tested by one person on Linux and
Windows in Bitwig Studio and Reaper. The macOS builds are built and checked
automatically (a self-test on both architectures, Apple's `auval`) but have not
been played on a Mac by the author. Reports from other hosts are welcome.

## License

Released under the terms in [LICENSE](LICENSE). Reference recordings and papers
used during development are not part of this repository and are not
redistributable.
