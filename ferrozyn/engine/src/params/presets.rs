//! Consumer locations from `Params/Presets.h`: where an envelope, LFO or
//! filter sits, which picks its defaults.
//!
//! The `Presets` base class itself (copy/paste, preset type strings) is left
//! out.

#![allow(non_upper_case_globals)]

/// `consumer_location_t`
pub type ConsumerLocation = i32;

/// The C++ name, as the filter code uses it.
#[allow(non_camel_case_types)]
pub type consumer_location_t = ConsumerLocation;

pub const ad_global_amp: ConsumerLocation = 0;
pub const ad_global_freq: ConsumerLocation = 1;
pub const ad_global_filter: ConsumerLocation = 2;

pub const ad_voice_amp: ConsumerLocation = 3;
pub const ad_voice_freq: ConsumerLocation = 4;
pub const ad_voice_filter: ConsumerLocation = 5;

pub const ad_voice_fm_amp: ConsumerLocation = 6;
pub const ad_voice_fm_freq: ConsumerLocation = 7;

pub const sub_freq: ConsumerLocation = 8;
pub const sub_filter: ConsumerLocation = 9;
pub const sub_bandwidth: ConsumerLocation = 10;

pub const in_effect: ConsumerLocation = 11;
pub const loc_unspecified: ConsumerLocation = 12;

pub const dynfilter_0: ConsumerLocation = 13;
pub const dynfilter_1: ConsumerLocation = 14;
pub const dynfilter_2: ConsumerLocation = 15;
pub const dynfilter_3: ConsumerLocation = 16;
pub const dynfilter_4: ConsumerLocation = 17;

/// `consumer_location_type_t`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsumerLocationType {
    Freq,
    Amp,
    Filter,
    Unspecified,
}
