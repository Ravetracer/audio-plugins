# Ferrozyn -- plan

A Rust port of ZynAddSubFX with the Zyn-Fusion interface, built on the AURA
framework (CLAP first, VST3 second, Slint editor). This file is the source of
truth for the design and the phases.

## Sources

| What | Where | Licence |
|---|---|---|
| ZynAddSubFX engine | github.com/zynaddsubfx/zynaddsubfx | GPL-2.0-or-later |
| Zyn-Fusion UI (Zest) | github.com/mruby-zest/mruby-zest-build | LGPL-2.1 |
| Zyn-Fusion build scripts | github.com/zynaddsubfx/zyn-fusion-build | WTFPL |
| AURA | github.com/LX-Audiolabs/aura (v0.16.1) | GPL-3.0-or-later |

Checkouts live in `_dev_/` (gitignored). The port is
**GPL-3.0-or-later**: AURA is GPL-3, Zyn is GPL-2-or-later. Like ReSIDent,
nothing from here may be copied into an MIT plugin of this repository.

## Design

- **Engine: a faithful port**, module by module, of `src/DSP`, `src/Synth`,
  `src/Effects`, `src/Params` and the parts of `src/Misc` that make sound
  (Master, Part, Microtonal, Controller, Bank). Goal: the same sound for the
  same preset, so the ~1000 instruments in Zyn's bank load and play as they
  did. Checked against the original: the C++ Zyn is built in the devbox and a
  small harness renders the same notes from the same preset; renders are
  compared per module (spectra and levels; bit-identity is not expected,
  FFTW vs rustfft and float order differ).
- **Presets: Zyn's XML** (`.xiz` instruments, `.xmz` master, gzip). The
  plugin state is a `.xmz`, so a state can be opened by the original Zyn and
  the other way round.
- **No rtosc / MiddleWare.** In Zyn the UI talks to the engine over OSC
  through MiddleWare, which also does the non-realtime work (PADsynth tables,
  OscilGen preparation, preset loads). Here: parameter changes through a
  lock-free queue, the non-realtime work on a worker thread, finished objects
  swapped in on the audio thread, never allocated there.
- **Host parameters: Zyn-Fusion's 16 automation slots**, as the original
  plugin exposes them, each mapped onto any parameter by MIDI learn / the
  automation editor. Zyn has thousands of parameters; exposing them all is
  neither what Zyn-Fusion did nor workable with VST3.
- **Editor: Slint**, re-creating Zyn-Fusion's screens and look. Zest's
  screens are QML (`src/mruby-zest/example/*.qml`, ~17k lines), which maps
  closely onto `.slint`. The visualisations (envelopes, LFO, filter response,
  harmonics, oscilloscope) are drawn from engine data sent to the editor.
- **Formats/platforms**: CLAP + VST3, Linux and Windows (cross-built in the
  devbox), macOS later through a GitHub workflow like the other plugins.

## Phases

0. **Setup** -- devbox (`devbox.sh`), AURA instrument skeleton, the C++
   reference build and render harness.
1. **Core voice** -- FFT wrapper, OscilGen, Envelope, LFO, AnalogFilter,
   SVFilter, FormantFilter, MoogFilter, CombFilter, Unison, ADnote, Part,
   Master, Controller. One ADsynth preset renders like the original.
2. **Presets** -- XML (`.xiz`/`.xmz`) load and save, the instrument bank,
   SUBnote, PADnote (tables on the worker thread), Resonance, Microtonal.
3. **Effects** -- Reverb, Echo, Chorus, Phaser, Alienwah, Distortion, EQ,
   DynamicFilter, Reverse, Sympathetic; insert, system and part effects.
4. **Plugin** -- state as `.xmz`, the 16 slots, MIDI learn, the 16 parts on
   MIDI channels, voice limits, self-test and offline renderer.
5. **Editor** -- the Zyn-Fusion screens in Slint.
6. **Release** -- Windows, manual, screenshots, demos, macOS workflow.

## Status

Phases 0-3 (engine) largely done as of 2026-12-07; phase 4 (plugin) done
except for the work that belongs to the editor; phase 5 is next.

- Ported and checked module by module against the C++ build (tests under
  `engine/tests/`): DSP filters, OscilGen, Resonance, Envelope, LFO,
  Controller, Microtonal, Portamento, ADnote, SUBnote, PADnote (with
  sample generation), every effect with EffectMgr, Part (kit, effects,
  `.xiz` loading) and Master (insertion and system effects).
- Whole instruments (`tools/batch-compare.sh`, one note, 2 s): of the bank,
  AD-only 207 of 254, SUB-only 67 of 73, PAD 211 of 308, instruments with
  effects or kits 320 of 662 are within -100 dB of the reference; 29 are
  worse than -60 dB. After the ADsynth fast-math pass (LFO, unison,
  frequency and amplitude groupings) the ADnote state is bit-exact given the
  same tables; what remains is FFT rounding (rustfft vs FFTW) amplified by
  FM/PM (carrier phase rounded to whole table samples), OscilGen's spectrum
  adjust, or resonant filters. Decided 2026-12-07: accepted, rustfft stays.
  The user listened to A/B renders of the eight worst cases (-18.6 to -53.1
  dB difference, `dist/ferrozyn-ab/`) and judged the difference inaudible in
  practice. FFTW_ESTIMATE picks sse2/avx codelets by CPU anyway, so the
  reference itself is machine-dependent.
- `.xmz` projects load and save (Master, Part, Microtonal, Controller,
  effects); the 42 example projects render within -63 to -127 dB (most
  below -75); with effects stripped all are below -98 dB. The rest comes
  from very low high-pass cutoffs (system reverb, EQ) that magnify any
  input difference: the reference itself moves by -62 to -73 dB when one
  part's volume changes by 16 ulp. The MIDI-learn slots (`<automation>`)
  load and save as Zyn's (see below).
- Known, accepted: last-bit differences where the reference calls glibc's
  vector libm (waveshaper types 1, 2, 4, 6, 14, 15; some fade-ins);
  SVFilter coefficients (2.8 ulp) and FormantFilter output (8e-7).

### Phase 4 (plugin), as of 2026-12-07

- `plugin/` (crate `ferrozyn`, CLAP id `de.ravetracer.ferrozyn`): AURA
  instrument, stereo out, MIDI in. Follows Zyn's DPF plugin: the engine
  runs in blocks of 32 samples through `GetAudioOutSamples` (one block
  behind, as in Zyn), MIDI is dispatched at its sample offsets (notes,
  poly aftertouch, controllers, pitch bend, bank select and program
  change), the audio thread `try_lock`s the master
  and outputs silence while the main thread holds it. A new project is built
  off the lock and swapped in.
- Engine additions, checked against the C++ with `--midi`/`--host` in both
  renderers: `Part::SetController`, `ReleaseAllKeys`,
  `ReleaseSustainedKeys`, `PolyphonicAftertouch`, the per-note
  controllers, `Master::setController` (NRPN included),
  `polyphonicAftertouch`, `GetAudioOutSamples`, `getalldata`/`putalldata`.
  Sustain, pitch bend, mod wheel/cutoff/Q/bandwidth, volume, expression,
  panning, reset, all notes/sounds off and host blocks of any size match
  the reference to the instrument's usual level (-92 to -139 dB, PAD
  bit-identical).
- State: `FRZN`, version, AURA's blob of the sixteen slot values, then the
  project as a gzip `.xmz` (`getalldata`). A bare project (Zyn's plugin
  state, an `.xmz` file) loads too. The saved XML equals what Zyn 3.0.7
  saves for the same project, value for value, for all 42 example projects
  (`tools/reference/resave.cpp`, `ferrozyn-render --save-xml`). Note: Zyn
  converts pre-3.0 files on load in a way its own save does not keep (the
  C++ re-save of `Supersaw.xmz` plays 9 dB different); the port does the
  same, and from the first 3.x save on a project round-trips exactly.
- Self-test: `tools/plugin-selftest.sh` loads the `.clap` through
  `tools/selftest` (a minimal CLAP host), plays five projects with notes and
  controllers in host blocks of 333, 32 and 1024 frames, round-trips the
  state into a second instance, and requires the output to equal
  `ferrozyn-render --plugin-load` byte for byte. Passes on Linux and, cross-
  built, under wine. It also checks the automation slots, bank select and
  program change, and the audio thread's memory pool (below).
  clap-validator: 35 passed, 9 skipped, 0 failed.
- Bundles: `tools/bundle.sh [--windows]` builds one binary for both
  formats (the `vst3` feature is on by default) and lays out
  `build-plugin/Ferrozyn.clap` and `Ferrozyn.vst3/Contents/x86_64-linux/
  Ferrozyn.so` (`build-plugin/windows/`, `x86_64-win/Ferrozyn.vst3`).
  Steinberg's validator (`tools/build-vst3-validator.sh [--windows]`,
  compiled from `CLAP/vst3sdk` without its cmake submodule): 46 of 47 on
  Linux and under wine. The one failure is `IProcessContextRequirements`,
  which AURA 0.16.1's VST3 wrapper does not implement; hosts do not
  require it. No VST3 host has loaded it yet.
- Parameter address space (`engine/src/ports/`): Zyn's rtosc port tree as
  static tables per struct (`HasPorts`), paths and metadata as Zyn's
  (`/part0/kit0/adpars/GlobalPar/AmpLfo/freq`), entry point
  `Master::set_port`/`get_port`/`port_meta`. Every parameter port of Zyn's
  `--dump-json-schema` is there with identical metadata except `config/`
  (`engine/tests/ports_schema.rs`, `master_tree`). Writes do
  what the C++ callbacks do (C type conversions before `rLIMIT`, change
  callbacks, timestamps, setters, kit synth allocation as MiddleWare's
  `kitEnable`, the generator drawn in the master's scope). Checked by
  `--osc t,path,type,value` in both renderers (zynrender dispatches the
  non-realtime OscilGen/PAD ports as MiddleWare does, chained messages
  included; `tools/compare/osc-compare.sh`): Part, Master, AD/SUB/PAD, LFO,
  envelope, filter, controller, OscilGen and every effect type incl. tempo
  sync write mid-note and match to the instrument's usual level (SUB and
  PAD bit-identical). PAD harmonic ports only mark the samples stale, as in
  Zyn (`ports::padnote::marks_samples_stale`); regenerating them is the
  plugin's job. Zyn segfaults on an effect's `numerator` write with no
  effect selected; here it only stores the value.
- Automation slots (`engine/src/misc/automation.rs`, 2026-12-07): rtosc's
  `AutomationMgr` (16 slots x 4 bindings) with the master's `automate/`
  ports (learn into a new or the active slot, value, name, midi-cc/nrpn,
  path, gain, offset, clear), MIDI learn and bound CC/NRPN in
  `Master::set_controller` (before the master's own handling, as Zyn),
  and `<automation>` load/save. Bindings look the parameter up in the
  static tables (`ports::lookup_meta`), so a port below a disabled kit
  item binds as in Zyn. Kept as rtosc does it: loading binds each entry at
  the slot's first free index but writes its gain/offset to the stored
  one; the first CC of an NRPN is learned as controller 0; clearing an
  idle slot shortens the learn queue. Checked against Zyn: 14 `--osc`/
  `--midi` cases (int, float, log, toggle, gain/offset, same-slot, CC and
  NRPN learn, direct midi-cc, clear, path rewrite, an effect) render
  identically (`tools/compare/auto-tests.sh`); a project with bindings
  (including a dead path and a missing mapping) resaves to the same XML
  as Zyn's and renders with CCs at its usual -93 dB;
  `engine/tests/automation.rs`. The plugin's sixteen slot parameters call
  `automate_set_slot` when the host value changes (Zyn's
  `setParameterValue`), never on load. A slot moved by a bound or learned
  MIDI controller is written back into its parameter and the host is asked
  to rescan the values (CLAP `rescan(VALUES)`; AURA's VST3 wrapper does
  not pass that on yet, so a VST3 host only sees it when it reads the
  value); a new master (project load, activation) only resyncs
  (`plugin-selftest.sh`, `--slots`). Not ported: the deprecated `midi`
  mapper (no bindings without an old interface).
- Bank select and program change (2026-12-07): `engine/src/misc/bank.rs`
  ports Zyn's `Bank` (root scan, `NNNN-name.xiz` slot rules, duplicate
  names, msb/lsb, `bank_select`), sorted with libstdc++'s `std::sort`
  (`util::cxx_sort`: not stable, and it decides which of two equal bank
  names is `[1]` and gets which MIDI bank number; checked against
  `std::sort` on 300 arrays). `tools/reference/dump_bank.cpp` against
  `examples/dump_bank.rs` on Zyn's banks plus a tree of edge cases
  (collisions, numbers past 160, `.xiz.bak`, folders named `.xiz`,
  `.bankdir`, two roots with one bank name): identical. The part swap is
  `Master::build_part` (MiddleWare's `loadPart`) and `swap_part` (the
  master's `load-part`: `cloneTraits`, effects created, the slot's name
  written); `--program t,part,file,name` in both renderers matches Zyn in
  8 cases (AD/PAD/SUB targets, empty slot, carried settings, controllers,
  a second part, two loads) at -102 to -134 dB
  (`tools/compare/program-tests.sh`). The plugin (`plugin/src/programs.rs`)
  does what Zyn's does: CC 0 is `bank/msb` + `bank/bank_select`, CC 32
  `bank/lsb`, a program change loads into every part on that channel; a
  loader thread owns the bank and builds the part, the audio thread swaps
  it in at the next block and hands the old one back to be freed (bounded
  queues, latest request per part wins). Banks: the roots and current
  bank of `~/.zynaddsubfxXML.cfg`, else Zyn's defaults, plus
  `<data>/Ferrozyn/banks/` and `banks/` beside the plugin binary
  (`Contents/Resources/banks/` in a VST3 bundle; Windows checked under
  wine). Deliberate difference (decided 2026-12-07): a program change to an
  empty slot (or with no bank, the default without a Zyn configuration)
  leaves the part alone; Zyn resets it to its defaults. The engine's
  `build_part` and the renderers keep Zyn's behaviour. `plugin-selftest.sh`
  runs a bank select + program change through the plugin.
- Realtime allocation (`plugin/src/rtalloc.rs`): Zyn allocates notes and
  effects on the audio thread from a TLSF pool that MiddleWare tops up. The
  port does the same under the global allocator: inside `process` and
  `reset`, allocations come from a TLSF pool (`rlsf`), 25 MB at first
  activation, 5 MB more from the loader thread below 4 MB free; frees go
  to whoever owns the address, on any thread. An exhausted pool falls back
  to the system and counts it (Zyn would drop the note). The self-test
  requires every audio-thread allocation to come from the pool and all of
  it to be returned, and watches the pool grow from a 1 MB start
  (`FERROZYN_POOL_STATS`, `FERROZYN_POOL_FIRST`); also under wine, where
  the audio-thread flag is a raw TLS slot (Rust has no native TLS on
  windows-gnu, and std's emulation would allocate inside the allocator).
- Test fixtures: 3.4 MB in 750 files (2.0 MB compressed). Trimmed on
  2026-12-07 from 4.0 MB by keeping fewer exact samples where the energy
  of every block is checked anyway (sub_note stride x3, pad_note notes
  halved, effects_a/b decimation x2); every case was kept. Regenerate a
  suite with its `tools/reference/build-dump-*.sh`.
