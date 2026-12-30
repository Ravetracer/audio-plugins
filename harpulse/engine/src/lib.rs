//! The sequencer, with no plugin or window code in it.
//!
//! Up to [`MAX_NOTES`] notes sit on rings around a centre, the lowest pitch
//! innermost, and all of them turn. Trigger bars stand still around the
//! circle; a note that passes an active bar plays. One full turn takes the
//! loop length, and the offsets decide how far apart the notes sit, which is
//! the whole rhythm.

pub mod bowls;
pub mod life;
pub mod patterns;
pub mod pitch;
pub mod rain;
pub mod seq;
pub mod shapes;
pub mod smf;
pub mod snow;
pub mod tables;
pub mod wheels;

/// The most notes one sequence can have.
pub const MAX_NOTES: usize = 96;
/// Trigger bars around the circle: eight of them 45 degrees apart, the first at
/// the top, then the eight halfway between those, the first after bar 0.
pub const BARS: usize = 16;

/// Where bar `b` stands, in sixteenths of a turn from the top.
#[must_use]
pub const fn bar_place(b: usize) -> usize {
    if b < BARS / 2 { 2 * b } else { 2 * (b - BARS / 2) + 1 }
}

/// The bar at a place.
#[must_use]
pub const fn bar_at(place: usize) -> usize {
    if place.is_multiple_of(2) { place / 2 } else { BARS / 2 + place / 2 }
}
