# Porting rules for the Ferrozyn engine

The engine is a faithful port of ZynAddSubFX 3.0.7
(`../_dev_/zynaddsubfx/src`). The goal is that every preset sounds the same,
so the port follows the C++ closely enough to be checked against it module by
module.

## Fidelity

- Port line by line. Keep the arithmetic in the same order, in the same
  precision: `float` is `f32`, `double` is `f64`, integer types keep their
  width and signedness where it changes a result (`unsigned char` parameters
  are `u8`, `int` is `i32`). Where C promotes a `float` expression to
  `double` (a `double` literal such as `1e-16`, or `pow` instead of `powf`),
  do the same.
- `RND`, `prng()` and friends (`crate::util`) must be called exactly where the
  C++ calls them and in the same order: the generator is shared, and one extra
  or missing draw shifts every later random value.
- The reference is built `-O3 -ffast-math` (every official build is), and
  GCC rewrites arithmetic before it runs. Write what the reference computes,
  not what its source says; `crate::fastmath` has the helpers and a table:
  - `x / C` is `x * (1.0 / C)` (`tools/recip-divs.py` does this to a file),
    and the constants of one product are folded: `1.5 * x / 127.0` is
    `x * (1.5 * (1.0 / 127.0))`. A literal divided by a literal stays a
    division (it is folded exactly).
  - `powf(2, x)` is `exp2f(x)`, `powf(C, x)` is `expf(ln C * x)`, with ln C
    a float literal (`tools/fastmath.py`); `powf(x, n)` for small integer n
    is a chain of multiplications (`fastmath::powi`), `powf(x, 1.5)` is
    `x * sqrtf(x)`.
  - `F2I` is the x87 `fistp` version: round half to even of `f - 0.5`
    (`globals::f2i`).
  When unsure, look the constant up in the reference object:
  `objcopy -O binary --only-section=.rodata.cst4 <file>.cpp.o` lists every
  float constant GCC kept. This matters most where a value feeds a phase
  accumulator: pitch arithmetic that rounds differently drifts audibly under
  phase modulation within a second.
- Remaining libm differences are accepted. FFTs use
  `crate::fft::FftWrapper` (FFTW conventions, rustfft underneath); results
  differ from FFTW in the last bits.
- Keep Zyn's quirks and bugs when they change the sound. Mark them with a
  comment: `// Zyn quirk: ...`.

## Names

- Types keep the C++ class names (`AnalogFilter`, `EnvelopeParams`).
- Parameter fields keep their C++ names (`Pfreq`, `PA_dt`, `Pstages`), so a
  reader can grep both trees. The crate allows non-snake-case names.
- Methods are the C++ names in snake case, splitting only at existing
  camel-case boundaries and lowering acronyms: `filterout`, `setfreq_and_q`,
  `getfromXML` -> `getfrom_xml`, `add2XML` -> `add2_xml`,
  `getrealfreq`, `defaults`.
- Files follow the C++ layout: `src/dsp/analog_filter.rs`,
  `src/params/filter_params.rs`, `src/synth/oscil_gen.rs`, ...

## What is left out

- rtosc: the `ports` tables, `rParam*` macros, `rChangeCb`. Where a port
  callback does more than store the value (recomputes something, bumps a
  timestamp), port that side effect as a method and note which port it came
  from.
- `WatchPoint`/`WatchManager` (UI scopes): omit, keep a `// watch:` comment
  where one was.
- `Allocator`: plain `Vec`/`Box`, allocated at construction. Nothing in a
  per-block audio path (`filterout`, `envout`, `lfoout`, `noteout`, effect
  `out`) may allocate.
- `Presets` copy/paste and the preset type strings.

## Shared state

- Zyn's parameter objects hold a pointer to the master `AbsTime`
  (`crate::time`) and stamp `last_update_timestamp`. Here they keep the
  timestamp field only; whatever needs the clock takes `&AbsTime`.
- Objects that hold a `const XParams &` in C++ to watch for edits (LFO,
  filters, notes) take `&XParams` as an argument of the method that reads it
  instead of storing a reference.
- `SYNTH_T` is `crate::globals::SynthT`, passed by reference.

## Tests

Every module is checked against the C++ build:

1. A small C++ program in `tools/reference/` drives the original class and
   writes its output (samples, tables, coefficients) to a fixture file.
2. The fixture goes to `engine/tests/fixtures/<module>/`; keep fixtures small
   (a few KB each, binary little-endian `f32` or text).
3. `engine/tests/<module>.rs` runs the Rust port with the same inputs and
   compares: bit-exact where the code has no libm/FFT calls, otherwise within
   a stated tolerance, with a comment saying why it is not exact.

Build the reference engine once with `./devbox.sh tools/build-reference.sh`
(it lands in `build-reference/`); link a dump program the way that script
links `zynrender`.

Whole instruments are compared with `tools/batch-compare.sh` (run inside the
devbox): it renders each `.xiz` of a list through `zynrender` and
`ferrozyn-render` with the same arguments and writes the RMS difference in dB
relative to the reference into `<outdir>/summary.txt`;
`tools/summarize.sh` buckets the result. `tools/classify-xiz.py` sorts the
bank by what an instrument uses (SUB, PAD, effects, kit mode), so a set can
be picked that the port already covers.

Both renderers re-seed the random generator (`--seed`) right before the
PADsynth wavetables are built and again right before `initialize_rt`
creates the effects: the draws made while loading are not reproduced, and
both steps draw (random phases, the effect LFOs). The reference builds the
wavetables on one thread; its default multi-threaded generator is not
deterministic.

A port that is too large for one pass can be split between parallel
workers, each in a copy of the crate under `build-ws/<name>/` (gitignored
through `*/build*/`) with its own target directory, owning a fixed set of
files; the results are merged into `engine/` and re-tested there.
