# Harpulse

`harpulse/` is a polyrhythmic MIDI generator played as a harp, in Rust on AURA.
Not built on `shared/`, not CMake: the *Rule for a shared change* does not cover
it and `release.sh` does not find it. `docs/PLAN.md` is the source of truth.
CLAP and VST3 for Linux, Windows and macOS since 0.4.0 (user, 2026-12-28), an Audio Unit
since 0.7.0 (user, 2026-12-29).

- **GPL-3.0-or-later** (AURA is GPL-3). Never copy its code into an MIT plugin.
- **Its own build container, Podman**: `harpulse/devbox.sh`. AURA is pinned to a
  git revision in `Cargo.toml`; baseview (five patches), AURA's CLAP crate (one), its VST3 crate (two) and its window (one) are
  vendored in `third_party/`. **A build takes four cores** and gives way to other
  work (user, 2026-12-28: other agents share the machine); run heavy builds one
  after another. Windows has a Rust of its own there, 1.96: what 1.101 builds crashes
  under wine (thread-locals).
- **`engine/`, `plugin/src/core/`, `plugin/ui/core/` and `tools/selftest` must
  not know about the harp.** Names, looks and wording come from
  `src/product.rs`, the parameter table from `src/table.rs`, the UI's words from
  the `Words` global; what is drawn and touched is `src/scene.rs` and
  `ui/harp.slint`, for the rain `src/rain.rs` and `ui/rain.slint`,
  for the snow `src/snow.rs` and `ui/snow.slint`, for the board of Life `src/life.rs` and
  `ui/life.slint`, for the bowls `src/bowls.rs` and `ui/bowls.slint`,
  for the shapes `src/shapes.rs` and `ui/shapes.slint`, for the wheels `src/wheels.rs` and `ui/wheels.slint`.
- **The Audio Unit** (`au/`) is clap-wrapper v0.18.0 around the finished CLAP, a version of
  its own fetched by `au/fetch.sh` with our patch for the notes' timing, not the root's
  `CLAP/`. `aumi`/`Hrpl`/`Rvtr` are permanent. It is built and tested on GitHub only.
- **Permanent:** the plugin id, parameter ids and names, the order of the lists
  in `engine/src/tables.rs`, and the defaults (presets list only what differs).
- **`flags` in a `#[param]` replace the default**, which is `automatable`: name it with the others
  (`automatable | modulatable`), or a host cannot automate the parameter and the Audio Unit leaves
  it out. That was so for 21 of them up to 0.8.0; the self-test looks at every one now.
- **Patterns (0.9.0, `core/bank.rs`, `engine/src/patterns.rs`):** the pattern that plays *is* the live
  state; its place in the bank is filled when another takes over. Parameters 200-203 belong to the
  project, not to a pattern. An undo step is one pattern or the whole bank. Locks go bank, layout, board, sketch, hoops.
- **State that is not a parameter must bump *Edits*** (`Model::touch`), or the
  host does not know the project changed.
- **Never run `cargo fmt`** on the sources: they are laid out by hand (about 120 wide), and it
  reflows every file.
- **Tests:** `./install.sh` runs all of them: unit tests, `selftest` (a CLAP
  host: timing, block sizes, hanging notes, keyboard mode, bypass, controllers,
  state) and every factory preset, `clap-validator`, then the VST3, which must play what the CLAP plays.
  `tools/windows-test.sh` does the same for Windows under wine. The editor is driven and photographed by
  `tools/editor-shot.sh` on a private Xvfb with the GL build (`SHOT_VST3=1`,
  `SHOT_WINE=1`); wgpu shows nothing
  there.
- **Release:** notes in `docs/releases/<version>.md`, commit, push, then push the tag
  `harpulse-v<version>`: `.github/workflows/harpulse.yml` builds and tests all
  systems and publishes. A push to the branch `harpulse-ci` is a trial that leaves
  its logs in the branch `harpulse-ci-results`; delete both afterwards.
- **Seven modes, Harp, Rain (0.5.0), Snow (0.6.0), Life (0.8.0), Bowls (0.10.0), Shapes (0.11.0) and Wheels (0.12.0)**, more may follow. The mode,
  the rain's layout, the snow's, the bowls' and the shapes' seeds, Life's painting, the shapes' `Sketch` (zones, lines, sizes) and the wheels' `Hoops` are state in `Snapshot`, not parameters;
  `scene.rs` passes on to `rain.rs`, `snow.rs`, `life.rs`, `bowls.rs`, `shapes.rs` and `wheels.rs`. In the snow, whatever is seen is heard (user, 2026-12-29). Ids from
  1000 are settings of what is selected (rain 1000, Life 1100, shapes 1200, wheels 1300, patterns 1900), never parameters. Never name the plugin that
  Rain is modelled on, nor the toy that Wheels is like (a trademark). Factory presets are listed by the number in
  their file's name. `docs/PLAN.md` has the rest.
- `scene.rs` works in the window's coordinates (1280 x 800). A `Path` in Slint
  is fitted into its element with room for its pen, which `Drawn` in
  `harp.slint` undoes: draw through it.
- Default look *Sage*: `#C7D5CD`, `#132F2B`, strings `#C2301F` and `#25499C`,
  the red and blue of a concert harp's C and F, here root and fifth.
