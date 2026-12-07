//! `Controller` (`Params/Controller.*`): a part's MIDI controller state and
//! what each controller does.
//!
//! Each C++ setter comes in two forms, `setX(int value)` (store the MIDI
//! value, then recompute) and `setX()` (recompute from the stored value after
//! a depth or mode change). Here they are `setX(value)` and `setX_data()`.
//! The C++ keeps a `SYNTH_T` reference it never reads; it is left out.

use crate::globals::midi_controllers::*;
use crate::time::AbsTime;
use crate::xml::XmlWrapper;

#[derive(Clone, Debug, Default)]
pub struct PitchWheel {
    pub data: i32,
    /// up and down bends may be different
    pub is_split: bool,
    /// cents
    pub bendrange: i16,
    pub bendrange_down: i16,
    /// the relative frequency (default 1.0)
    pub relfreq: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Expression {
    pub data: i32,
    pub relvolume: f32,
    pub receive: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Panning {
    pub data: i32,
    pub pan: f32,
    pub depth: u8,
}

#[derive(Clone, Debug, Default)]
pub struct FilterCutoff {
    pub data: i32,
    pub relfreq: f32,
    pub depth: u8,
}

#[derive(Clone, Debug, Default)]
pub struct FilterQ {
    pub data: i32,
    pub relq: f32,
    pub depth: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Bandwidth {
    pub data: i32,
    pub relbw: f32,
    pub depth: u8,
    pub exponential: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ModWheel {
    pub data: i32,
    pub relmod: f32,
    pub depth: u8,
    pub exponential: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FmAmp {
    pub data: i32,
    pub relamp: f32,
    pub receive: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Volume {
    pub data: i32,
    pub volume: f32,
    pub receive: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Sustain {
    pub data: i32,
    pub sustain: i32,
    pub receive: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PortamentoCtl {
    pub data: i32,
    pub portamento: bool,
    /// whether the portamento MIDI events are received
    pub receive: bool,
    /// whether legato playing is needed to get portamento
    pub automode: bool,
    /// the glide time, exponentially 0 .. 1.93 s
    pub time: u8,
    /// whether the time is proportional to the distance spanned
    pub proportional: bool,
    /// rate of proportional portamento
    pub propRate: u8,
    /// depth of proportional portamento
    pub propDepth: u8,
    /// the threshold of enabling portamento
    pub pitchthresh: u8,
    /// enable the portamento only below (false) / above (true) the threshold
    pub pitchthreshtype: bool,
    /// how the time differs between up and down glides: 0 only down,
    /// 1-63 up is shorter, 64 equal, 65-126 down is shorter, 127 only up
    pub updowntimestretch: u8,
}

#[derive(Clone, Debug, Default)]
pub struct ResonanceCenter {
    pub data: i32,
    pub relcenter: f32,
    pub depth: u8,
}

#[derive(Clone, Debug, Default)]
pub struct ResonanceBandwidth {
    pub data: i32,
    pub relbw: f32,
    pub depth: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Nrpn {
    pub parhi: i32,
    pub parlo: i32,
    pub valhi: i32,
    pub vallo: i32,
    /// saved to disk by Master
    pub receive: bool,
}

#[derive(Clone, Debug)]
pub struct Controller {
    pub pitchwheel: PitchWheel,
    pub expression: Expression,
    pub panning: Panning,
    pub filtercutoff: FilterCutoff,
    pub filterq: FilterQ,
    pub bandwidth: Bandwidth,
    pub modwheel: ModWheel,
    pub fmamp: FmAmp,
    pub volume: Volume,
    pub sustain: Sustain,
    pub portamento: PortamentoCtl,
    pub resonancecenter: ResonanceCenter,
    pub resonancebandwidth: ResonanceBandwidth,
    pub NRPN: Nrpn,
    pub last_update_timestamp: i64,
}

impl Default for Controller {
    fn default() -> Self {
        Self::new()
    }
}

impl Controller {
    /// `Controller(synth, time)`
    pub fn new() -> Self {
        let mut c = Controller {
            pitchwheel: PitchWheel::default(),
            expression: Expression::default(),
            panning: Panning::default(),
            filtercutoff: FilterCutoff::default(),
            filterq: FilterQ::default(),
            bandwidth: Bandwidth::default(),
            modwheel: ModWheel::default(),
            fmamp: FmAmp::default(),
            volume: Volume::default(),
            sustain: Sustain::default(),
            portamento: PortamentoCtl::default(),
            resonancecenter: ResonanceCenter::default(),
            resonancebandwidth: ResonanceBandwidth::default(),
            NRPN: Nrpn::default(),
            last_update_timestamp: 0,
        };
        c.defaults();
        c.resetall();
        c
    }

    pub fn defaults(&mut self) {
        self.pitchwheel.bendrange = 200; // 2 halftones
        self.pitchwheel.bendrange_down = 0; // unused by default
        self.pitchwheel.is_split = false;
        self.expression.receive = true;
        self.panning.depth = 64;
        self.filtercutoff.depth = 64;
        self.filterq.depth = 64;
        self.bandwidth.depth = 64;
        self.bandwidth.exponential = false;
        self.modwheel.depth = 80;
        self.modwheel.exponential = false;
        self.fmamp.receive = true;
        self.volume.receive = true;
        self.sustain.receive = true;
        self.NRPN.receive = true;

        self.portamento.portamento = false;
        self.portamento.automode = true;
        self.portamento.proportional = false;
        self.portamento.propRate = 80;
        self.portamento.propDepth = 90;
        self.portamento.receive = true;
        self.portamento.time = 64;
        self.portamento.updowntimestretch = 64;
        self.portamento.pitchthresh = 3;
        self.portamento.pitchthreshtype = true;

        self.resonancecenter.depth = 64;
        self.resonancebandwidth.depth = 64;

        self.setportamento(0);
    }

    pub fn resetall(&mut self) {
        self.setpitchwheel(0); // center
        self.setexpression(127);
        self.setpanning(64);
        self.setfiltercutoff(64);
        self.setfilterq(64);
        self.setbandwidth(64);
        self.setmodwheel(64);
        self.setfmamp(127);
        self.setvolume(127);
        self.setsustain(0);
        self.setresonancecenter(64);
        self.setresonancebw(64);

        // reset the NRPN
        self.NRPN.parhi = -1;
        self.NRPN.parlo = -1;
        self.NRPN.valhi = -1;
        self.NRPN.vallo = -1;
    }

    /// The side effect every port has (`rChangeCbBase`): stamp the edit.
    /// The ports of the depths, ranges and modes also call the matching
    /// `setX_data()` first.
    pub fn changed(&mut self, time: &AbsTime) {
        self.last_update_timestamp = time.time();
    }

    pub fn setpitchwheel(&mut self, value: i32) {
        self.pitchwheel.data = value;
        self.setpitchwheel_data();
    }

    pub fn setpitchwheel_data(&mut self) {
        let value = self.pitchwheel.data;
        let mut cents = value as f32 * (1.0 / 8192.0);
        if self.pitchwheel.is_split && cents < 0.0 {
            cents *= self.pitchwheel.bendrange_down as f32;
        } else {
            cents *= self.pitchwheel.bendrange as f32;
        }
        self.pitchwheel.relfreq = crate::fastmath::pow2(cents * (1.0 / 1200.0));
    }

    pub fn setexpression(&mut self, value: i32) {
        self.expression.data = value;
        self.setexpression_data();
    }

    pub fn setexpression_data(&mut self) {
        let value = self.expression.data;
        if self.expression.receive {
            debug_assert!(value <= 127); // to protect what's left of JML's hearing
            self.expression.relvolume = value as f32 * (1.0 / 127.0);
        } else {
            self.expression.relvolume = 1.0;
        }
    }

    pub fn setpanning(&mut self, value: i32) {
        self.panning.data = value;
        self.setpanning_data();
    }

    pub fn setpanning_data(&mut self) {
        let value = self.panning.data;
        self.panning.pan = (value as f32 * (1.0 / 128.0) - 0.5) * (self.panning.depth as f32 * (1.0 / 64.0));
    }

    pub fn setfiltercutoff(&mut self, value: i32) {
        self.filtercutoff.data = value;
        self.setfiltercutoff_data();
    }

    pub fn setfiltercutoff_data(&mut self) {
        let value = self.filtercutoff.data;
        // 3.3219 = log2(10)
        self.filtercutoff.relfreq =
            (value as f32 - 64.0) * self.filtercutoff.depth as f32 * (1.0 / 4096.0) * 3.321928;
    }

    pub fn setfilterq(&mut self, value: i32) {
        self.filterq.data = value;
        self.setfilterq_data();
    }

    pub fn setfilterq_data(&mut self) {
        let value = self.filterq.data;
        self.filterq.relq =
            crate::fastmath::powc(3.4011974_f32, (value as f32 - 64.0) * (1.0 / 64.0) * (self.filterq.depth as f32 * (1.0 / 64.0)));
    }

    pub fn setbandwidth(&mut self, value: i32) {
        self.bandwidth.data = value;
        self.setbandwidth_data();
    }

    pub fn setbandwidth_data(&mut self) {
        let value = self.bandwidth.data;
        if !self.bandwidth.exponential {
            let mut tmp = crate::fastmath::powc(3.218876_f32, crate::fastmath::pow1_5(self.bandwidth.depth as f32 * (1.0 / 127.0))) - 1.0;
            if value < 64 && self.bandwidth.depth >= 64 {
                tmp = 1.0;
            }
            self.bandwidth.relbw = (value as f32 * (1.0 / 64.0) - 1.0) * tmp + 1.0;
            if self.bandwidth.relbw < 0.01 {
                self.bandwidth.relbw = 0.01;
            }
        } else {
            self.bandwidth.relbw =
                crate::fastmath::powc(3.218876_f32, (value as f32 - 64.0) * (1.0 / 64.0) * (self.bandwidth.depth as f32 * (1.0 / 64.0)));
        }
    }

    pub fn setmodwheel(&mut self, value: i32) {
        self.modwheel.data = value;
        self.setmodwheel_data();
    }

    pub fn setmodwheel_data(&mut self) {
        let value = self.modwheel.data;
        if !self.modwheel.exponential {
            let mut tmp =
                crate::fastmath::powc(3.218876_f32, crate::fastmath::pow1_5(self.modwheel.depth as f32 * (1.0 / 127.0)) * 2.0) * (1.0 / 25.0);
            if value < 64 && self.modwheel.depth >= 64 {
                tmp = 1.0;
            }
            self.modwheel.relmod = (value as f32 * (1.0 / 64.0) - 1.0) * tmp + 1.0;
            if self.modwheel.relmod < 0.0 {
                self.modwheel.relmod = 0.0;
            }
        } else {
            self.modwheel.relmod =
                crate::fastmath::powc(3.218876_f32, (value as f32 - 64.0) * (1.0 / 64.0) * (self.modwheel.depth as f32 * (1.0 / 80.0)));
        }
    }

    pub fn setfmamp(&mut self, value: i32) {
        self.fmamp.data = value;
        self.setfmamp_data();
    }

    pub fn setfmamp_data(&mut self) {
        let value = self.fmamp.data;
        self.fmamp.relamp = value as f32 * (1.0 / 127.0);
        if self.fmamp.receive {
            self.fmamp.relamp = value as f32 * (1.0 / 127.0);
        } else {
            self.fmamp.relamp = 1.0;
        }
    }

    pub fn setvolume(&mut self, value: i32) {
        self.volume.data = value;
        self.setvolume_data();
    }

    pub fn setvolume_data(&mut self) {
        let value = self.volume.data;
        if self.volume.receive {
            debug_assert!(value <= 127);
            self.volume.volume = value as f32 * (1.0 / 127.0);
        } else {
            self.volume.volume = 1.0;
        }
    }

    pub fn setsustain(&mut self, value: i32) {
        self.sustain.data = value;
        self.setsustain_data();
    }

    pub fn setsustain_data(&mut self) {
        let value = self.sustain.data;
        if self.sustain.receive {
            self.sustain.sustain = if value < 64 { 0 } else { 1 };
        } else {
            self.sustain.sustain = 0;
        }
    }

    /// Enable or disable portamento: a 0-127 MIDI value, 64 and above
    /// enables.
    pub fn setportamento(&mut self, value: i32) {
        self.portamento.data = value;
        if self.portamento.receive {
            self.portamento.portamento = value >= 64;
        }
    }

    pub fn setresonancecenter(&mut self, value: i32) {
        self.resonancecenter.data = value;
        self.setresonancecenter_data();
    }

    pub fn setresonancecenter_data(&mut self) {
        let value = self.resonancecenter.data;
        self.resonancecenter.relcenter = 3.0f32
            .powf((value as f32 - 64.0) * (1.0 / 64.0) * (self.resonancecenter.depth as f32 * (1.0 / 64.0)));
    }

    pub fn setresonancebw(&mut self, value: i32) {
        self.resonancebandwidth.data = value;
        self.setresonancebw_data();
    }

    pub fn setresonancebw_data(&mut self) {
        let value = self.resonancebandwidth.data;
        self.resonancebandwidth.relbw = 1.5f32
            .powf((value as f32 - 64.0) * (1.0 / 64.0) * (self.resonancebandwidth.depth as f32 * (1.0 / 127.0)));
    }

    /// The pending NRPN as `(parhi, parlo, valhi, vallo)`, or `None` when
    /// there is none or NRPNs are not received (the C++ returns 1 then).
    pub fn getnrpn(&self) -> Option<(i32, i32, i32, i32)> {
        if !self.NRPN.receive {
            return None;
        }
        if self.NRPN.parhi < 0 || self.NRPN.parlo < 0 || self.NRPN.valhi < 0 || self.NRPN.vallo < 0
        {
            return None;
        }
        Some((self.NRPN.parhi, self.NRPN.parlo, self.NRPN.valhi, self.NRPN.vallo))
    }

    /// Used for RPNs and NRPNs: `type_` is the controller number.
    pub fn setparameternumber(&mut self, type_: u32, value: i32) {
        match type_ as i32 {
            C_NRPNHI => {
                self.NRPN.parhi = value;
                self.NRPN.valhi = -1;
                self.NRPN.vallo = -1; // clear the values
            }
            C_NRPNLO => {
                self.NRPN.parlo = value;
                self.NRPN.valhi = -1;
                self.NRPN.vallo = -1; // clear the values
            }
            C_DATAENTRYHI if self.NRPN.parhi >= 0 && self.NRPN.parlo >= 0 => {
                self.NRPN.valhi = value;
            }
            C_DATAENTRYLO if self.NRPN.parhi >= 0 && self.NRPN.parlo >= 0 => {
                self.NRPN.vallo = value;
            }
            _ => {}
        }
    }

    pub fn add2_xml(&self, xml: &mut XmlWrapper) {
        xml.addpar("pitchwheel_bendrange", self.pitchwheel.bendrange as i32);
        xml.addpar("pitchwheel_bendrange_down", self.pitchwheel.bendrange_down as i32);
        xml.addparbool("pitchwheel_split", self.pitchwheel.is_split);
        xml.addparbool("expression_receive", self.expression.receive);
        xml.addpar("panning_depth", self.panning.depth as i32);
        xml.addpar("filter_cutoff_depth", self.filtercutoff.depth as i32);
        xml.addpar("filter_q_depth", self.filterq.depth as i32);
        xml.addpar("bandwidth_depth", self.bandwidth.depth as i32);
        xml.addpar("mod_wheel_depth", self.modwheel.depth as i32);
        xml.addparbool("mod_wheel_exponential", self.modwheel.exponential);
        xml.addparbool("fm_amp_receive", self.fmamp.receive);
        xml.addparbool("volume_receive", self.volume.receive);
        xml.addparbool("sustain_receive", self.sustain.receive);

        xml.addparbool("portamento_receive", self.portamento.receive);
        xml.addpar("portamento_time", self.portamento.time as i32);
        xml.addpar("portamento_pitchthresh", self.portamento.pitchthresh as i32);
        xml.addpar("portamento_pitchthreshtype", self.portamento.pitchthreshtype as i32);
        xml.addpar("portamento_portamento", self.portamento.portamento as i32);
        xml.addparbool("portamento_auto", self.portamento.automode);
        xml.addpar("portamento_updowntimestretch", self.portamento.updowntimestretch as i32);
        xml.addpar("portamento_proportional", self.portamento.proportional as i32);
        xml.addpar("portamento_proprate", self.portamento.propRate as i32);
        xml.addpar("portamento_propdepth", self.portamento.propDepth as i32);

        xml.addpar("resonance_center_depth", self.resonancecenter.depth as i32);
        xml.addpar("resonance_bandwidth_depth", self.resonancebandwidth.depth as i32);
    }

    /// Note: the derived values (`relfreq`, `pan`, ...) are not recomputed
    /// here, as in the C++.
    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper) {
        self.pitchwheel.bendrange =
            xml.getpar("pitchwheel_bendrange", self.pitchwheel.bendrange as i32, -6400, 6400) as i16;
        self.pitchwheel.bendrange_down = xml.getpar(
            "pitchwheel_bendrange_down",
            self.pitchwheel.bendrange_down as i32,
            -6400,
            6400,
        ) as i16;
        self.pitchwheel.is_split = xml.getparbool("pitchwheel_split", self.pitchwheel.is_split);
        self.expression.receive = xml.getparbool("expression_receive", self.expression.receive);
        self.panning.depth = xml.getpar127("panning_depth", self.panning.depth as i32) as u8;
        self.filtercutoff.depth =
            xml.getpar127("filter_cutoff_depth", self.filtercutoff.depth as i32) as u8;
        self.filterq.depth = xml.getpar127("filter_q_depth", self.filterq.depth as i32) as u8;
        self.bandwidth.depth = xml.getpar127("bandwidth_depth", self.bandwidth.depth as i32) as u8;
        self.modwheel.depth = xml.getpar127("mod_wheel_depth", self.modwheel.depth as i32) as u8;
        self.modwheel.exponential =
            xml.getparbool("mod_wheel_exponential", self.modwheel.exponential);
        self.fmamp.receive = xml.getparbool("fm_amp_receive", self.fmamp.receive);
        self.volume.receive = xml.getparbool("volume_receive", self.volume.receive);
        self.sustain.receive = xml.getparbool("sustain_receive", self.sustain.receive);

        self.portamento.receive = xml.getparbool("portamento_receive", self.portamento.receive);
        self.portamento.automode = xml.getparbool("portamento_auto", self.portamento.automode);
        self.portamento.time = xml.getpar127("portamento_time", self.portamento.time as i32) as u8;
        self.portamento.pitchthresh =
            xml.getpar127("portamento_pitchthresh", self.portamento.pitchthresh as i32) as u8;
        self.portamento.pitchthreshtype = xml.getpar(
            "portamento_pitchthreshtype",
            self.portamento.pitchthreshtype as i32,
            0,
            1,
        ) != 0;
        self.portamento.portamento =
            xml.getpar("portamento_portamento", self.portamento.portamento as i32, 0, 1) != 0;
        self.portamento.updowntimestretch = xml
            .getpar127("portamento_updowntimestretch", self.portamento.updowntimestretch as i32)
            as u8;
        self.portamento.proportional =
            xml.getpar("portamento_proportional", self.portamento.proportional as i32, 0, 1) != 0;
        self.portamento.propRate =
            xml.getpar127("portamento_proprate", self.portamento.propRate as i32) as u8;
        self.portamento.propDepth =
            xml.getpar127("portamento_propdepth", self.portamento.propDepth as i32) as u8;

        self.resonancecenter.depth =
            xml.getpar127("resonance_center_depth", self.resonancecenter.depth as i32) as u8;
        self.resonancebandwidth.depth =
            xml.getpar127("resonance_bandwidth_depth", self.resonancebandwidth.depth as i32) as u8;
    }
}
