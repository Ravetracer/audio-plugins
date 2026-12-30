//! Harpulse: a harp that plays polyrhythms, as MIDI.
//!
//! `core/` is everything that does not know it is a harp: parameters, state,
//! presets, recording, the window and the editor's logic. What makes it one is
//! here: `product.rs` (names and looks), `table.rs` (the parameters as the host
//! sees them), `scene.rs` (the harp and what the pointer does to it), `rain.rs`,
//! `snow.rs`, `life.rs`, `bowls.rs`, `shapes.rs` and `wheels.rs` (the same for the other modes).

macro_rules! core {
    ($($file:literal $name:ident)*) => { $(
        #[path = $file]
        mod $name;
    )* };
}
core! {
    "core/bank.rs" bank
    "core/dnd/mod.rs" dnd
    "core/editor/mod.rs" editor
    "core/glue.rs" glue
    "core/library.rs" library
    "core/paint.rs" paint
    "core/params.rs" params
    "core/settings.rs" settings
    "core/shared.rs" shared
    "core/state.rs" state
    "core/window.rs" window
}
mod bowls;
mod shapes;
mod life;
mod product;
mod rain;
mod scene;
mod snow;
mod table;
mod wheels;

use glue::Plugin;

#[cfg(feature = "clap")]
aura::export!(Plugin);
#[cfg(feature = "vst3")]
aura::export_vst3!(Plugin<true>);
