//! `PresetExtractor.cpp`: the clipboard behind every C and P button.
//!
//! Zyn's copy finds the object at a URL through its `self` port, writes it
//! with `add2XML` into a branch named after its preset type and keeps the
//! text with that type. A paste reads the text back into a new object
//! built from the branch named after the *target's* type, so an amplitude
//! envelope does not paste into a frequency envelope, and hands it to the
//! target's `paste`. Array copies (`/presets/copy url i`) write one voice
//! of an ADDsynth under the type with an `n` appended.
//!
//! Here the objects are found through the port tree
//! ([`Node::presets_at`](crate::ports::Node::presets_at)) and implement
//! [`Presets`]. Envelopes and LFOs paste through their own `paste`, as in
//! Zyn (which leaves the envelope's `Prepeating` alone). The other classes
//! are reset to their defaults and read the XML in place, which is what a
//! new object, `getfromXML` and a `paste` that copies every field amount
//! to; the clipboard XML is written in full (`minimal = false`), so every
//! field is in it. The objects stay where they are, so running notes keep
//! their references, and each paste stamps the object for them.

#![allow(non_upper_case_globals)]

use crate::effects::effect_mgr::EffectMgr;
use crate::misc::master::Master;
use crate::params::ad_note_parameters::ADnoteParameters;
use crate::params::envelope_params::EnvelopeParams;
use crate::params::filter_params::FilterParams;
use crate::params::lfo_params::LFOParams;
use crate::params::pad_note_parameters::PADnoteParameters;
use crate::params::presets::*;
use crate::params::sub_note_parameters::SUBnoteParameters;
use crate::ports::Node;
use crate::synth::oscil_gen::OscilGen;
use crate::synth::resonance::Resonance;
use crate::time::AbsTime;
use crate::xml::XmlWrapper;

/// Zyn's `Presets`/`PresetsArray`: an object with a clipboard type.
pub trait Presets {
    /// `type`, as `setpresettype` left it.
    fn preset_type(&self) -> &'static str;
    /// `add2XML`
    fn add_xml(&mut self, xml: &mut XmlWrapper);
    /// A new object from `xml` (inside the type's branch), pasted in.
    fn paste_xml(&mut self, xml: &mut XmlWrapper, time: &AbsTime);
    /// `add2XMLsection` (`PresetsArray` only): false if there is none.
    fn add_xml_section(&mut self, _xml: &mut XmlWrapper, _n: usize) -> bool {
        false
    }
    /// `defaults(n)`, `getfromXMLsection` and `pasteArray`.
    fn paste_xml_section(&mut self, _xml: &mut XmlWrapper, _n: usize, _time: &AbsTime) -> bool {
        false
    }
}

/// `PresetsStore::clipboard`
#[derive(Clone, Debug, Default)]
pub struct Clipboard {
    pub data: String,
    pub ty: String,
}

/// The clipboard's name for a type (`Presets::copy`): the LFOs share one.
fn clip_type(ty: &str) -> &str {
    if ty.contains("Plfo") { "Plfo" } else { ty }
}

/// `presetCopy` / `presetCopyArray`: the object at `url` (a path ending in
/// `/`, as Zest's `extern`) into `clip`. False if there is no object with a
/// clipboard type at `url`, which Zyn only warns about.
pub fn preset_copy(m: &mut Master, url: &str, index: Option<usize>, clip: &mut Clipboard) -> bool {
    let Some(obj) = m.presets_at(url.trim_matches('/')) else {
        return false;
    };
    let mut xml = XmlWrapper::new();
    xml.minimal = false;
    let mut ty = obj.preset_type().to_owned();
    if index.is_some() {
        ty.push('n');
    }
    let ty = clip_type(&ty).to_owned();
    xml.beginbranch(&ty);
    let ok = match index {
        Some(n) => obj.add_xml_section(&mut xml, n),
        None => {
            obj.add_xml(&mut xml);
            true
        }
    };
    if !ok {
        return false;
    }
    xml.endbranch();
    clip.data = xml.get_xml_data();
    clip.ty = ty;
    true
}

/// `presetPaste` / `presetPasteArray`: `clip` into the object at `url`.
/// False if nothing was pasted (no object, no data, another type).
pub fn preset_paste(m: &mut Master, url: &str, index: Option<usize>, clip: &Clipboard) -> bool {
    if clip.data.len() < 20 {
        return false;
    }
    let mut xml = XmlWrapper::new();
    if xml.put_xml_data(&clip.data).is_err() {
        return false;
    }
    let time = m.time.clone();
    let Some(obj) = m.presets_at(url.trim_matches('/')) else {
        return false;
    };
    let mut ty = clip_type(obj.preset_type()).to_owned();
    if index.is_some() {
        ty.push('n');
    }
    if !xml.enterbranch(&ty) {
        return false;
    }
    match index {
        Some(n) => obj.paste_xml_section(&mut xml, n, &time),
        None => {
            obj.paste_xml(&mut xml, &time);
            true
        }
    }
}

/// `clipboard-type`
pub fn clipboard_type(clip: &Clipboard) -> &str {
    &clip.ty
}

impl Presets for EnvelopeParams {
    fn preset_type(&self) -> &'static str {
        // The `*init` that `init(loc)` picks sets the type.
        match self.loc {
            ad_global_amp | ad_voice_amp | ad_voice_fm_amp => "Penvamplitude",
            ad_global_freq | ad_voice_freq | ad_voice_fm_freq | sub_freq => "Penvfrequency",
            ad_global_filter | ad_voice_filter | sub_filter => "Penvfilter",
            sub_bandwidth => "Penvbandwidth",
            _ => "",
        }
    }
    fn add_xml(&mut self, xml: &mut XmlWrapper) {
        self.add2_xml(xml);
    }
    fn paste_xml(&mut self, xml: &mut XmlWrapper, time: &AbsTime) {
        let mut t = EnvelopeParams::new(64, false);
        t.getfrom_xml(xml);
        self.paste(&t, time);
    }
}

impl Presets for LFOParams {
    fn preset_type(&self) -> &'static str {
        match self.loc {
            ad_global_freq | ad_voice_freq => "Plfofrequency",
            ad_global_amp | ad_voice_amp => "Plfoamplitude",
            ad_global_filter | ad_voice_filter => "Plfofilter",
            _ => "",
        }
    }
    fn add_xml(&mut self, xml: &mut XmlWrapper) {
        self.add2_xml(xml);
    }
    fn paste_xml(&mut self, xml: &mut XmlWrapper, time: &AbsTime) {
        let mut t = LFOParams::new();
        t.getfrom_xml(xml);
        self.paste(&t, time);
    }
}

/// The in-place paste: defaults, the XML, then `$after`.
macro_rules! in_place {
    ($T:ty, $ty:expr, |$o:ident, $time:ident| $after:expr) => {
        impl Presets for $T {
            fn preset_type(&self) -> &'static str {
                $ty
            }
            fn add_xml(&mut self, xml: &mut XmlWrapper) {
                self.add2_xml(xml);
            }
            fn paste_xml(&mut self, xml: &mut XmlWrapper, $time: &AbsTime) {
                self.defaults();
                self.getfrom_xml(xml);
                let $o = self;
                $after
            }
        }
    };
}

in_place!(FilterParams, "Pfilter", |o, time| o.param_changed(Some(time)));
in_place!(SUBnoteParameters, "Psubsynth", |o, time| o.param_changed(Some(time)));
in_place!(PADnoteParameters, "Ppadsynth", |o, time| o.param_changed(Some(time)));
in_place!(Resonance, "Presonance", |_o, _time| {});
in_place!(OscilGen, "Poscilgen", |_o, _time| {});
// `getfromXML` only stores the settings; `init` applies them as Zyn's
// `paste` does (`changeeffectrt`, `changepresetrt`, `changesettingsrt`).
in_place!(EffectMgr, "Peffect", |o, time| {
    o.init(time);
    o.cleanup()
});

impl Presets for ADnoteParameters {
    fn preset_type(&self) -> &'static str {
        "Padsynth"
    }
    fn add_xml(&mut self, xml: &mut XmlWrapper) {
        self.add2_xml(xml);
    }
    fn paste_xml(&mut self, xml: &mut XmlWrapper, time: &AbsTime) {
        self.defaults();
        self.getfrom_xml(xml);
        self.last_update_timestamp = time.time();
    }
    fn add_xml_section(&mut self, xml: &mut XmlWrapper, n: usize) -> bool {
        self.add2_xmlsection(xml, n);
        true
    }
    fn paste_xml_section(&mut self, xml: &mut XmlWrapper, n: usize, time: &AbsTime) -> bool {
        if n >= crate::globals::NUM_VOICES {
            return false;
        }
        self.defaults_voice(n);
        self.getfrom_xmlsection(xml, n);
        self.last_update_timestamp = time.time();
        true
    }
}
