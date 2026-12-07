//! Ferrozyn's synthesis engine: ZynAddSubFX, ported to Rust.
//!
//! Module by module after the C++ sources (`src/DSP`, `src/Synth`,
//! `src/Effects`, `src/Params`, `src/Misc`). Names follow the original so the
//! two can be read side by side: types are the C++ class names, parameter
//! fields keep their C++ names (`PVolume`, `Pfreq`, ...), methods are the C++
//! method names in snake case.
#![allow(non_snake_case)]
#![allow(clippy::too_many_arguments)]
// Zyn's constants (PI, LOG_2, ...) are its own float literals, kept as they are.
#![allow(clippy::approx_constant)]

pub mod containers;
pub mod dsp;
pub mod effects;
pub mod fastmath;
pub mod fft;
pub mod globals;
pub mod misc;
pub mod params;
pub mod ports;
pub mod synth;
pub mod time;
pub mod util;
pub mod xml;
