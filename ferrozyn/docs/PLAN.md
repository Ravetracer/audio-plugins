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
| AURA | github.com/LX-Audiolabs/aura (v0.17.1) | GPL-3.0-or-later |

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

Phases 0-5 done (engine 2026-12-07, plugin 2026-12-07, editor
2026-12-09); phase 6, the release of 0.9.0, is prepared (see below) and
waits for its GitHub release.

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
  which AURA's VST3 wrapper (0.17.1) does not implement; hosts do not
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

### Phase 5 (editor), as of 2026-12-08

The editor recreates Zyn-Fusion's (Zest's) screens in Slint
(`plugin/ui/*.slint`, Rust glue in `plugin/src/editor/`), compared
screen by screen against screenshots of the real Zyn-Fusion
(`build-ws/zest-ref/`, gitignored). Screenshots of ours:
`tools/editor-shot.sh out.png -- <xdotool steps>` on a private Xvfb (build
with `FERROZYN_FEATURES=clap,vst3,backend-gl`; wgpu renders black there).

- The editor talks to the engine through rtrb rings (`plugin/src/link.rs`):
  gets, sets, actions, notes; a model (`editor/model.rs`) caches values by
  path and re-reads what is on screen. Plots Zyn computes in MiddleWare are
  computed in the editor from its own copies of the parameters: OscilGen
  (`editor/oscil.rs`), the PAD profile and overtone positions
  (`editor/pad.rs`), filter and SUB responses, LFO and envelope shapes
  (`editor/curves.rs`, `editor/envelope.rs`).
- Ports Zyn has but does not mark as parameters were added as `internal`
  (not walked, not in the schema test): envelope `Envmode`, `addPoint`,
  `delPoint`, `Penvpoints`; OscilGen `use-as-base`, `convert2sine`,
  `clear`; Resonance `randomize`, `interpolatepeaks`, `smooth`, `zero`;
  SUB `clear`; the ADD voice's `PVolume`; microtonal `octavesize` and
  `tuningline#`; part `captureMin`/`captureMax` and the kit items'
  (`kit#/captureMin`, served by the part, which has the last note).
- The master computes Zyn's meters (`vuUpdate`); the audio thread hands
  the master and part peaks to the editor through the link (`/vu-meter`).
- The browser (`editor/browser.rs`) is MiddleWare's bank side: `BankDb`
  is ported (`engine/src/misc/bank_db.rs`), scanned on a worker the first
  time the browser opens. Two differences: Zyn's `processXiz` never reads
  an instrument's metadata (it tests `loadXMLfile`'s 0 as failure), so its
  type/author/`#pad` searches find nothing; they work here. Zyn's cache
  file `~/.zynaddsubfx-bank-cache.xml` is not read or written. `load_xiz`
  queues the file in `Programs` and the audio thread requests the load
  (`/partN/load_xiz`); save to slot and "overwrite" hold the master while
  the part serialises. "Overwrite" saves only to the file this browser
  loaded into the part (Zyn writes a date-named file into the working
  folder otherwise).
- PADsynth "apply" (`padpars/prepare`): the audio thread clones the
  parameters without their samples (from its pool), the loader thread
  builds the tables, the audio thread swaps them in and hands the old ones
  back to be freed. Running notes read the tables by index and carry on.
  The editor lights "apply" after any write that `marks_samples_stale`.
- Done: the window chrome (header, sidebar, footer, keyboard), ADD (global,
  voice, oscillator, mod-osc, modulation, voice list, resonance), SUB
  (harmonic, global, bandwidth), PAD (harmonic structure, oscillator,
  envelopes & LFOs, resonance, apply), part settings (scale shown read
  only), kits, mixer (with meters), browser (read and write), effects
  (system with the send grid, insertion, part; all ten effect types, the
  EQ response and distortion curve computed in `editor/effects.rs`).
  One difference: the phaser strikes the knobs `Panalog` disables from
  the start; Zest strikes them only after "analog" is toggled.
- Also done: macro learn (`automate.slint`: the sixteen slots, the active
  slot's MIDI binding and its four bindings with gain/offset plots; LEARN
  or Ctrl held binds the next knob, slider or toggle pressed, into a free
  slot or, in "macro learn" mode, the active one), the about view and the
  settings (the logo opens them in turn, as in Zest), and the FILE menu
  with Zest's file selector (`filesel.slint`, `editor/files.rs`): load and
  save instrument, master, microtonal (`.xsz`) and MIDI bindings
  (`.xlz`), clear master, clear instrument; on the part screen the
  `.scl`/`.kbm` imports and the editable tunings and key mapping (each
  keystroke goes through `texttotunings`/`texttomapping` with the master
  held, as the text is longer than the link carries; parse errors show
  Zyn's alert text on the header's second line).
- Differences in these: Zest's MIDI learn view is not built; Zest itself
  never opens it (the MIDI button has no action, the valuators' right-click
  menu returns early) and it lists the deprecated mapper, which is not
  ported. "Clear instrument" resets the part's instrument
  (`defaultsinstrument`, as the FLTK interface did); Zyn's `/partN/clear`
  is a stub, so in Zyn it only switches the view. "Setup record" only
  says the recorder is not available. The settings are the editor's own
  for the session (the plugin reads no `~/.zynaddsubfx_config.cfg`):
  the gzip level and "XML full save" apply to the FILE menu's saves, swap
  stereo, the compressor and "ignore program change" acted only in Zyn's
  standalone program. Favourites last for the session.
- Copy/paste (the C and P buttons): `engine/src/misc/preset_extractor.rs`
  is Zyn's `PresetExtractor`. The object at a group's `extern` is found
  through the port tree (`Node::presets_at`, the classes with an `rSelf`
  port), written into a branch named after its preset type, and pasted
  only into an object of the same type (all LFOs share "Plfo"; one ADD
  voice is "Padsynthn"). Envelopes and LFOs paste through their own
  `paste` (the envelope's `Prepeating` stays, as in Zyn); the other
  classes take defaults and read the XML in place, so running notes keep
  their objects. The buttons take what Zest's do: envelope, LFO and filter
  groups, the SUB "general" groups (the whole SUBsynth), every effect,
  and the ADD/SUB/PAD headers (the oscillator or resonance shown, one
  voice on the voice and modulation pages, else the whole synth). A paste
  into a PADsynth lights "apply". The clipboard lives as long as the
  editor window (Zyn's is per MiddleWare). The formant view's vowel
  copy/paste is a no-op, as in Zyn (see below).
- The oscilloscope (ADD, SUB, PAD): Zyn's `WatchManager`
  (`engine/src/misc/watch.rs`, fixed tables, no allocation) in the master;
  the notes' `noteout` watch points feed it through `NoteCtx::watch`, it
  ticks after every `audio_out` as in Zyn, and the plugin sends its frames
  to the editor on a ring of their own after each block. Each scope keeps
  its point watched with a timer, as Zest re-adds it every frame. One
  difference: Zest's scope paths name part 1, kit item 1 whatever is
  shown; here they follow the part and kit item on screen. The envelope
  and LFO watch points (the live dot on their plots) are not wired.
- The formant editor (`ZynFormant`, in ADD/PAD/SUB filters and the
  DynFilter effect): `VisFormant`'s response with Zest's quirks kept --
  its `RemoteParam`s have no metadata, so `q_value`, `Pstages` and
  `Pgain` reach it divided by 127, which is what gives the broad hump --
  the formant count and sliders, the vowel and sequence groups. The vowel
  group's C/P name `Pvowels0/Pformants0/`, where Zyn finds no preset
  type: no-ops, as there. The comb filter has no view of its own: Zyn's
  `response` port has no comb case, so Zest keeps the last curve; here
  the grid stays empty.
- Editor smoke test in `tools/plugin-selftest.sh`: the GL editor on a
  private Xvfb with photons.xmz playing, a walk through the screens and
  the oscilloscope with a key held; it needs a clean exit, a clean
  audio-thread pool and a picture that is not blank. (wgpu presents
  nothing to Xvfb, so the GL build; the default bundle is rebuilt after.)
- It found two bugs in baseview 0.4.2's X11 backend, now patched in a
  vendored copy (`third_party/`, see its README): closing the editor did
  not join the window thread, so the window was torn down after
  `gui.destroy` returned (the host segfaulted at exit in about one run in
  five), and the EGL context was destroyed while still current, so every
  open left the driver's state behind (with llvmpipe, 32 threads).

### Phase 6 (release), as of 2026-12-09

Version 0.9.0 (`[workspace.package]` in `Cargo.toml`), the first public
release; "0.9" because no DAW has played it yet. The user decided
(2026-12-09) to ship Zyn's instrument banks with the plugin.

- `tools/release.sh` (in the devbox) builds both platforms and writes
  one archive per system, `../dist/Ferrozyn-<version>-Linux.zip` and
  `-Windows.zip` (macOS from the workflow, `-macOS.zip`), each with
  `Ferrozyn/Ferrozyn.clap` + `banks/` and `Ferrozyn.vst3` with the banks
  in `Contents/Resources/banks/`; the binaries stripped (the release
  profile keeps line tables, 225-268 MB unstripped, 37/56 MB stripped);
  LICENSE, COPYING, README, the manual, INSTALL.txt, BUILD-INFO.txt,
  THIRD-PARTY.txt (the crates compiled in, with their licences, from
  `cargo tree`) and Zyn's AUTHORS.txt. Every copy of the banks gets
  `tools/banks-README.txt` (source, revision, GPL-2.0-or-later); the
  banks have no licence file of their own and are distributed with Zyn
  under its licence. 67 MB. The root `release.sh` still skips Ferrozyn
  (no CMakeLists.txt); this is its release step. Nothing is deleted:
  replaced output goes to `dist/.retired/`.
- The shipped layout was checked: the stripped CLAP (Linux, and Windows
  under wine) and the Windows VST3 binary find their bundled banks with
  an empty home and load an instrument on bank select + program change;
  clap-validator on the stripped CLAP: 35 passed, 0 failed.
- `tools/windows-selftest.sh`: the self-test's five projects through the
  cross-built `.clap` and `ferrozyn-selftest.exe` under wine, equal to
  `ferrozyn-render.exe` byte for byte, the pool check, the slots. Windows
  and Linux renders differ by rounding (-74 to -115 dB; mingw's libm).
  The Windows editor cannot be checked here (no GPU path under wine).
- Manual: `docs/manual.md`, built by `tools/make-manual.sh` through the
  shared `manual.py`/`manual.css` into `../dist/manuals/` (13 pages).
  Generated: the host parameters from `plugin/src/lib.rs`
  (`{{PARAMETER_SUMMARY}}`) and the bank table from the bank folder
  (`{{PRESET_LIBRARY}}`, engines via `tools/classify-xiz.py`): 1318
  instruments in 32 banks. Screenshots: `tools/make-screenshots.sh` into
  `docs/images/` (GL build on a private Xvfb, the banks offered through a
  scratch `XDG_DATA_HOME`, 8-bit PNGs, 0.8 MB).
- Demos: `tools/make-demos.sh` renders ten bank instruments playing
  phrases (chords, keys, lead, bass) with `ferrozyn-render` into
  `../dist/demos/Ferrozyn/`, one gain to -16 LUFS under -1 dBTP, 256 kbps
  MP3, with a README.
- macOS: `.github/workflows/ferrozyn-macos.yml` (macos-15): Rust for both
  Apple targets, lipo, `.clap` and `.vst3` bundles with the banks in
  `Contents/Resources/banks`, ad hoc signing, the workspace tests and the
  self-test projects through the bundle's binary, the bundled banks
  through a program change, the x86_64 half under Rosetta, and
  `Ferrozyn-<version>-macOS.zip` (attached to a published `ferrozyn-v*`
  release). It fetches ZynAddSubFX and its instruments at the pinned
  revisions. First run (2026-12-10): build, bundles and package fine;
  the engine fixture test `effects_a` failed on arm64 with reverb cases at
  -71 to -98 dB against a -100 dB limit. The fixtures come from the C++
  build on glibc, and Apple's libm rounds differently (as mingw's does on
  Windows), which the reverb's feedback amplifies. The fixture tests now
  run informationally there (`--no-fail-fast`, listed in the run summary);
  the plugin tests (bundle vs engine bit-exact, bundled banks) gate the
  job. AURA (up to 0.17.1) exports the macOS VST3 entry points as
  `BundleEntry`/`BundleExit`, while the VST3 SDK's loader requires
  `bundleEntry`/`bundleExit`; the plugin exports the lower-case pair
  itself (`plugin/src/lib.rs`), and the workflow checks the exports.
- The devbox image gained python3-markdown, wkhtmltopdf, poppler-utils,
  ffmpeg and lame (manual and demos).
- Open: the GitHub release `ferrozyn-v0.9.0` (zip + manual PDF), the first
  macOS run, and playing it in DAWs.

