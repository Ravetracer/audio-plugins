//! `src/Effects`: the effects and their manager.

pub mod alienwah;
pub mod chorus;
pub mod comb_filter_bank;
pub mod distortion;
pub mod dynamic_filter;
pub mod echo;
pub mod effect;
pub mod effect_lfo;
pub mod effect_mgr;
pub mod eq;
pub mod phaser;
pub mod reverb;
pub mod reverse;
pub mod sympathetic;

pub use effect::{Effect, EffectBase, EffectParams};
