//! The port tables against Zyn's own `--dump-json-schema`.

mod ports_common;

use ferrozyn_engine::misc::master::Master;
use ferrozyn_engine::misc::part::{Kit, Part};
use ferrozyn_engine::params::envelope_params::EnvelopeParams;
use ferrozyn_engine::params::lfo_params::LFOParams;
use ports_common::{check, check_where};

#[test]
fn lfo_params() {
    check::<LFOParams>("LFOParams", "/part[0,15]/kit[0,15]/adpars/GlobalPar/AmpLfo", false);
}

#[test]
fn envelope_params() {
    check::<EnvelopeParams>("EnvelopeParams", "/part[0,15]/kit[0,15]/adpars/GlobalPar/AmpEnvelope", false);
}

#[test]
fn part() {
    check::<Part>("Part", "/part[0,15]", false);
}

#[test]
fn kit() {
    check::<Kit>("Kit", "/part[0,15]/kit[0,15]", false);
}

/// The master's own parameters, the routing arrays included.
#[test]
fn master() {
    check_where::<Master>("Master", "", |k| {
        !k.contains('/') || k.starts_with("Psysefxvol") || k.starts_with("sysefxfrom")
    });
}

/// The whole tree from the root, against Zyn's whole schema, except what
/// is not ported yet (`automate/`, `config/`).
#[test]
fn master_tree() {
    check_where::<Master>("Master", "", |k| !k.starts_with("config/"));
}
