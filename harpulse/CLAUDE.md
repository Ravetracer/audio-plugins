# Harpulse

`harpulse/` is a polyrhythmic MIDI generator played as a harp, in Rust on AURA.
Not built on `shared/`, not CMake: the *Rule for a shared change* does not cover
it and `release.sh` does not find it. `docs/PLAN.md` is the source of truth.
CLAP on Linux only so far; other formats and systems are to be discussed with
the user first.

- **GPL-3.0-or-later** (AURA is GPL-3). Never copy its code into an MIT plugin.
- **Its own build container, Podman**: `harpulse/devbox.sh`. AURA is pinned to a
  git revision in `Cargo.toml`; baseview is vendored with four patches in
  `third_party/`.
- **`engine/`, `plugin/src/core/`, `plugin/ui/core/` and `tools/selftest` must
  not know about the harp.** Names, looks and wording come from
  `src/product.rs`, the parameter table from `src/table.rs`, the UI's words from
  the `Words` global; what is drawn and touched is `src/scene.rs` and
  `ui/harp.slint`.
- **Permanent:** the plugin id, parameter ids and names, the order of the lists
  in `engine/src/tables.rs`, and the defaults (presets list only what differs).
- **State that is not a parameter must bump *Edits*** (`Model::touch`), or the
  host does not know the project changed.
- **Tests:** `./install.sh` runs all of them: unit tests, `selftest` (a CLAP
  host: timing, block sizes, hanging notes, keyboard mode, bypass, controllers,
  state) and every factory preset. The editor is driven and photographed by
  `tools/editor-shot.sh` on a private Xvfb with the GL build; wgpu shows nothing
  there.
- `scene.rs` works in the window's coordinates (1280 x 800). A `Path` in Slint
  is fitted into its element with room for its pen, which `Drawn` in
  `harp.slint` undoes: draw through it.
- Default look *Sage*: `#C7D5CD`, `#132F2B`, strings `#C2301F` and `#25499C`,
  the red and blue of a concert harp's C and F, here root and fifth.
