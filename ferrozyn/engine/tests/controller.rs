//! `Controller` against the C++: a sequence of MIDI controller and
//! parameter changes, with every derived value after each
//! (`fixtures/envlfo/controller.txt`).

mod envlfo_util;

use envlfo_util::*;
use ferrozyn_engine::params::controller::Controller;

fn state(c: &Controller) -> (Vec<f32>, Vec<i32>) {
    let (r, a, b, d, e) = match c.getnrpn() {
        Some((a, b, d, e)) => (0, a, b, d, e),
        // the C++ leaves the outputs untouched (0 in the dump)
        None => (1, 0, 0, 0, 0),
    };
    (
        vec![
            c.pitchwheel.relfreq,
            c.expression.relvolume,
            c.panning.pan,
            c.filtercutoff.relfreq,
            c.filterq.relq,
            c.bandwidth.relbw,
            c.modwheel.relmod,
            c.fmamp.relamp,
            c.volume.volume,
            c.resonancecenter.relcenter,
            c.resonancebandwidth.relbw,
        ],
        vec![c.sustain.sustain, c.portamento.portamento as i32, r, a, b, d, e],
    )
}

fn parse_state(s: &str) -> (Vec<f32>, Vec<i32>) {
    let t: Vec<&str> = s.split_whitespace().collect();
    let mut f: Vec<f32> = t[..9].iter().map(|x| hexf(x)).collect();
    let i: Vec<i32> = t[9..16].iter().map(|x| x.parse().unwrap()).collect();
    f.push(hexf(t[16]));
    f.push(hexf(t[17]));
    (f, i)
}

fn apply(c: &mut Controller, op: &str) {
    let mut it = op.split_whitespace();
    let k = it.next().unwrap();
    let v: i32 = it.next().map(|x| x.parse().unwrap()).unwrap_or(0);
    let w: i32 = it.next().map(|x| x.parse().unwrap()).unwrap_or(0);
    match k {
        "pw" => c.setpitchwheel(v),
        "split" => {
            c.pitchwheel.is_split = v != 0;
            c.setpitchwheel_data();
        }
        "bend" => {
            c.pitchwheel.bendrange = v as i16;
            c.setpitchwheel_data();
        }
        "benddown" => {
            c.pitchwheel.bendrange_down = v as i16;
            c.setpitchwheel_data();
        }
        "exp" => c.setexpression(v),
        "expr_rcv" => {
            c.expression.receive = v != 0;
            c.setexpression_data();
        }
        "pan" => c.setpanning(v),
        "pan_d" => {
            c.panning.depth = v as u8;
            c.setpanning_data();
        }
        "fc" => c.setfiltercutoff(v),
        "fc_d" => {
            c.filtercutoff.depth = v as u8;
            c.setfiltercutoff_data();
        }
        "fq" => c.setfilterq(v),
        "fq_d" => {
            c.filterq.depth = v as u8;
            c.setfilterq_data();
        }
        "bw" => c.setbandwidth(v),
        "bw_d" => {
            c.bandwidth.depth = v as u8;
            c.setbandwidth_data();
        }
        "bw_exp" => {
            c.bandwidth.exponential = v != 0;
            c.setbandwidth_data();
        }
        "mw" => c.setmodwheel(v),
        "mw_d" => {
            c.modwheel.depth = v as u8;
            c.setmodwheel_data();
        }
        "mw_exp" => {
            c.modwheel.exponential = v != 0;
            c.setmodwheel_data();
        }
        "fm" => c.setfmamp(v),
        "fm_rcv" => {
            c.fmamp.receive = v != 0;
            c.setfmamp_data();
        }
        "vol" => c.setvolume(v),
        "vol_rcv" => {
            c.volume.receive = v != 0;
            c.setvolume_data();
        }
        "sus" => c.setsustain(v),
        "sus_rcv" => {
            c.sustain.receive = v != 0;
            c.setsustain_data();
        }
        "port" => c.setportamento(v),
        "port_rcv" => c.portamento.receive = v != 0,
        "rc" => c.setresonancecenter(v),
        "rc_d" => {
            c.resonancecenter.depth = v as u8;
            c.setresonancecenter_data();
        }
        "rbw" => c.setresonancebw(v),
        "rbw_d" => {
            c.resonancebandwidth.depth = v as u8;
            c.setresonancebw_data();
        }
        "pn" => c.setparameternumber(v as u32, w),
        "nrpn_rcv" => c.NRPN.receive = v != 0,
        "reset" => c.resetall(),
        "defaults" => c.defaults(),
        _ => panic!("unknown op {op}"),
    }
}

#[test]
fn controller_matches_cpp() {
    let text = fixture("controller.txt");
    let mut c = Controller::new();
    let mut n = 0;
    for l in text.lines() {
        let (op, want) = if let Some(s) = l.strip_prefix("init") {
            (None, s)
        } else {
            let s = l.strip_prefix("op ").unwrap();
            let (op, rest) = s.split_once('|').unwrap();
            (Some(op), rest)
        };
        if let Some(op) = op {
            apply(&mut c, op);
        }
        let (gf, gi) = state(&c);
        let (wf, wi) = parse_state(want);
        let what = op.unwrap_or("init");
        // powf (libm) in the exponential curves; -ffast-math in the
        // reference. These are gain/frequency factors: 1e-6 relative.
        compare(what, &gf, &wf, 1e-6, 0.0);
        assert_eq!(gi, wi, "{what}: sustain/portamento/nrpn");
        n += 1;
    }
    assert!(n > 60);
}
