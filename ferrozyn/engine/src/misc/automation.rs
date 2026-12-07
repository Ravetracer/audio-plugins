//! `rtosc::AutomationMgr` (`rtosc/src/cpp/automations.cpp`) with the
//! master's `automate/` ports (`Misc/Master.cpp`) and its XML
//! (`Master::saveAutomation`/`loadAutomation`).
//!
//! Sixteen slots of four bindings each. A binding maps the slot's 0..1
//! value onto one parameter path through a line set by gain and offset;
//! a slot is driven by the host (the plugin's sixteen parameters), by a MIDI
//! CC or NRPN bound to it, or learned from the next one that arrives.
//!
//! The manager never touches the engine itself. Where Zyn sends an OSC
//! message to its backend (`setSlot`), the methods here call a `backend`
//! closure with the path and value; [`Master`](crate::misc::master::Master)
//! passes one that writes through its port tree.
//!
//! The arithmetic is rtosc's, which is built without fast-math: the mapping
//! mixes float fields with double constants, and that is kept.

use crate::port_meta;
use crate::ports::{Kind, Meta, Value, set_cstr};
use crate::xml::{XmlNode, XmlWrapper};

pub const NSLOTS: usize = 16;
pub const PER_SLOT: usize = 4;
pub const NCONTROL: usize = 8;

const C_DATAENTRYHI: i32 = 0x06;
const C_DATAENTRYLO: i32 = 0x26;
const C_NRPNHI: i32 = 99;
const C_NRPNLO: i32 = 98;

/// Slot names and parameter paths are `char[128]`.
const NAME_LEN: usize = 128;

#[derive(Clone, Debug, PartialEq)]
pub struct AutomationMapping {
    /// 0 linear, 1 logarithmic
    pub control_scale: i32,
    /// 0 simple linear (the first four control points), 1 piecewise
    pub control_type: i32,
    pub control_points: [f32; NCONTROL],
    pub npoints: i32,
    pub upoints: i32,
    pub gain: f32,
    pub offset: f32,
}

impl Default for AutomationMapping {
    fn default() -> Self {
        AutomationMapping {
            control_scale: 0,
            control_type: 0,
            control_points: [0.0; NCONTROL],
            npoints: NCONTROL as i32,
            upoints: 0,
            gain: 100.0,
            offset: 0.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Automation {
    /// If the binding is assigned to anything.
    pub used: bool,
    /// If the binding is in use.
    pub active: bool,
    pub relative: bool,
    pub param_base_value: f32,
    pub param_path: String,
    /// `i`, `f`, `T`, or 0 when unused.
    pub param_type: u8,
    pub param_min: f32,
    pub param_max: f32,
    pub param_step: f32,
    pub map: AutomationMapping,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutomationSlot {
    pub active: bool,
    pub used: bool,
    /// Its place in the learn queue (1 learns next), or -1.
    pub learning: i32,
    /// -1 or channel * 128 + CC.
    pub midi_cc: i32,
    /// -1 or the NRPN number.
    pub midi_nrpn: i32,
    pub current_state: f32,
    pub name: String,
    pub automations: [Automation; PER_SLOT],
}

impl AutomationSlot {
    fn new(i: usize) -> Self {
        AutomationSlot {
            active: false,
            used: false,
            learning: -1,
            midi_cc: -1,
            midi_nrpn: -1,
            current_state: 0.0,
            name: format!("Slot {}", i + 1),
            automations: Default::default(),
        }
    }
}

/// The NRPN the manager assembles from CC 99/98/6/38. rtosc leaves these
/// uninitialised; they start as "nothing selected" here.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Nrpn {
    parhi: i32,
    parlo: i32,
    valhi: i32,
    vallo: i32,
}

impl Default for Nrpn {
    fn default() -> Self {
        Nrpn { parhi: -1, parlo: -1, valhi: -1, vallo: -1 }
    }
}

/// `rtosc::AutomationMgr(16, 4, 8)`. `Default` is an empty manager with no
/// slots, which allocates nothing (for `mem::take`); [`AutomationMgr::new`]
/// is the master's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutomationMgr {
    pub slots: Vec<AutomationSlot>,
    /// The slot a macro learn appends to.
    pub active_slot: i32,
    pub learn_queue_len: i32,
    /// Set when the bindings changed (a user interface redraws them).
    pub damaged: bool,
    nrpn: Nrpn,
}

/// Looks up a parameter's metadata by its path, as rtosc's `apropos`
/// does on the master's port tree.
pub type MetaLookup<'a> = &'a dyn Fn(&str) -> Option<Meta>;

/// Where `setSlot` sends its writes.
pub type Backend<'a> = &'a mut dyn FnMut(&str, Value);

impl AutomationMgr {
    pub fn new() -> Self {
        AutomationMgr {
            slots: (0..NSLOTS).map(AutomationSlot::new).collect(),
            active_slot: 0,
            learn_queue_len: 0,
            damaged: false,
            nrpn: Nrpn::default(),
        }
    }

    fn nslots(&self) -> i32 {
        self.slots.len() as i32
    }

    /// Fills binding `ind` of `slot` from the parameter's metadata; the
    /// shared part of `createBinding` and `setSlotSubPath`. False if the
    /// parameter cannot be bound.
    fn bind(&mut self, slot: usize, ind: usize, path: &str, lookup: MetaLookup) -> bool {
        // The automation ports themselves are not learnable (`value` is
        // `no learn`; the others have no bounds).
        if path.trim_start_matches('/').starts_with("automate/") {
            return false;
        }
        let Some(meta) = lookup(path) else {
            return false; // "port does not exist"
        };
        let toggle = meta.kind == Kind::T;
        if (meta.min.is_none() || meta.max.is_none()) && !toggle {
            return false; // "No bounds known"
        }
        self.slots[slot].used = true;
        let au = &mut self.slots[slot].automations[ind];
        au.used = true;
        au.active = true;
        au.param_type = match meta.kind {
            Kind::F => b'f',
            Kind::T => b'T',
            _ => b'i',
        };
        if au.param_type == b'T' {
            au.param_min = 0.0;
            au.param_max = 1.0;
        } else {
            au.param_min = meta.min.unwrap_or(0.0) as f32;
            au.param_max = meta.max.unwrap_or(0.0) as f32;
        }
        au.param_path.clear();
        set_cstr(&mut au.param_path, path, NAME_LEN);
        if meta.scale.is_some_and(|s| s.contains("log")) {
            au.map.control_scale = 1;
            au.param_min = meta.logmin.map_or(au.param_min, |l| l as f32).ln();
            au.param_max = au.param_max.ln();
        } else {
            au.map.control_scale = 0;
        }
        true
    }

    /// `createBinding`: binds `path` to the first free binding of `slot`.
    pub fn create_binding(&mut self, slot: usize, path: &str, start_midi_learn: bool, lookup: MetaLookup) {
        let Some(ind) = self.slots[slot].automations.iter().position(|a| !a.used) else {
            return;
        };
        // createBinding checks the port before it looks for a free binding;
        // a refused port leaves everything as it was either way.
        if !self.bind(slot, ind, path, lookup) {
            return;
        }
        let au = &mut self.slots[slot].automations[ind];
        au.map.gain = 100.0;
        au.map.offset = 0.0;
        self.update_mapping(slot as i32, ind as i32);

        let s = &mut self.slots[slot];
        if start_midi_learn && s.learning == -1 && s.midi_cc == -1 {
            self.learn_queue_len += 1;
            s.learning = self.learn_queue_len;
        }
        self.damaged = true;
    }

    /// `updateMapping`: the line through the parameter's range, scaled by
    /// gain and moved by offset (both in percent).
    pub fn update_mapping(&mut self, slot_id: i32, sub: i32) {
        if slot_id >= self.nslots() || slot_id < 0 || sub >= PER_SLOT as i32 || sub < 0 {
            return;
        }
        let au = &mut self.slots[slot_id as usize].automations[sub as usize];
        let mn = au.param_min;
        let mx = au.param_max;
        // float + float, then double
        let center = ((mn + mx) as f64 * (0.5 + au.map.offset as f64 / 100.0)) as f32;
        let range = (((mx - mn) * au.map.gain) as f64 / 100.0) as f32;
        au.map.upoints = 2;
        au.map.control_points[0] = 0.0;
        au.map.control_points[1] = (center as f64 - range as f64 / 2.0) as f32;
        au.map.control_points[2] = 1.0;
        au.map.control_points[3] = (center as f64 + range as f64 / 2.0) as f32;
    }

    /// `setSlot`: sets every binding of the slot, then the slot's state.
    pub fn set_slot(&mut self, slot_id: i32, value: f32, backend: Backend) {
        if slot_id >= self.nslots() || slot_id < 0 {
            return;
        }
        for i in 0..PER_SLOT as i32 {
            self.set_slot_sub(slot_id, i, value, backend);
        }
        self.slots[slot_id as usize].current_state = value;
    }

    /// `setSlotSub`: one binding's write.
    pub fn set_slot_sub(&self, slot_id: i32, par: i32, value: f32, backend: Backend) {
        if slot_id >= self.nslots() || slot_id < 0 || par >= PER_SLOT as i32 || par < 0 {
            return;
        }
        let au = &self.slots[slot_id as usize].automations[par as usize];
        if !au.used {
            return;
        }
        let mn = au.param_min;
        let mx = au.param_max;
        let a = au.map.control_points[1];
        let b = au.map.control_points[3];
        let v = value * (b - a) + a;
        let clamp = |v: f32| {
            if v > mx {
                mx
            } else if v < mn {
                mn
            } else {
                v
            }
        };
        let arg = match au.param_type {
            b'i' => Value::I(clamp(v).round() as i32),
            b'f' => {
                let mut v = clamp(v);
                if au.map.control_scale == 1 {
                    v = v.exp();
                }
                Value::F(v)
            }
            b'T' | b'F' => Value::T(v > 0.5),
            _ => return,
        };
        backend(&au.param_path, arg);
    }

    /// `getSlot`
    pub fn get_slot(&self, slot_id: i32) -> f32 {
        if slot_id >= self.nslots() || slot_id < 0 {
            return 0.0;
        }
        self.slots[slot_id as usize].current_state
    }

    /// `clearSlot`
    pub fn clear_slot(&mut self, slot_id: i32) {
        if slot_id >= self.nslots() || slot_id < 0 {
            return;
        }
        let learning = self.slots[slot_id as usize].learning;
        // `if(s.learning)`: -1 counts as learning too, as in rtosc.
        if learning != 0 {
            self.learn_queue_len -= 1;
        }
        for s in &mut self.slots {
            if s.learning > learning {
                s.learning -= 1;
            }
        }
        let s = &mut self.slots[slot_id as usize];
        s.active = false;
        s.used = false;
        s.learning = -1;
        s.midi_cc = -1;
        s.midi_nrpn = -1;
        s.current_state = 0.0;
        s.name = format!("Slot {}", slot_id + 1);
        for i in 0..PER_SLOT as i32 {
            self.clear_slot_sub(slot_id, i);
        }
        self.damaged = true;
    }

    /// `clearSlotSub`
    pub fn clear_slot_sub(&mut self, slot_id: i32, sub: i32) {
        if slot_id >= self.nslots() || slot_id < 0 || sub >= PER_SLOT as i32 || sub < 0 {
            return;
        }
        let a = &mut self.slots[slot_id as usize].automations[sub as usize];
        a.used = false;
        a.active = false;
        a.relative = false;
        a.param_base_value = 0.0;
        a.param_path.clear();
        a.param_type = 0;
        a.param_min = 0.0;
        a.param_max = 0.0;
        a.param_step = 0.0;
        a.map.gain = 100.0;
        a.map.offset = 0.0;
        self.damaged = true;
    }

    /// `setSlotSubPath`: rebinds one binding, keeping its gain and offset.
    pub fn set_slot_sub_path(&mut self, slot: i32, ind: i32, path: &str, lookup: MetaLookup) {
        if slot >= self.nslots() || slot < 0 || !(0..PER_SLOT as i32).contains(&ind) {
            return;
        }
        if self.bind(slot as usize, ind as usize, path, lookup) {
            self.update_mapping(slot, ind);
            self.damaged = true;
        }
    }

    pub fn set_slot_sub_gain(&mut self, slot_id: i32, sub: i32, f: f32) {
        if slot_id >= self.nslots() || slot_id < 0 || sub >= PER_SLOT as i32 || sub < 0 {
            return;
        }
        self.slots[slot_id as usize].automations[sub as usize].map.gain = f;
    }

    pub fn get_slot_sub_gain(&self, slot_id: i32, sub: i32) -> f32 {
        if slot_id >= self.nslots() || slot_id < 0 || sub >= PER_SLOT as i32 || sub < 0 {
            return 0.0;
        }
        self.slots[slot_id as usize].automations[sub as usize].map.gain
    }

    pub fn set_slot_sub_offset(&mut self, slot_id: i32, sub: i32, f: f32) {
        if slot_id >= self.nslots() || slot_id < 0 || sub >= PER_SLOT as i32 || sub < 0 {
            return;
        }
        self.slots[slot_id as usize].automations[sub as usize].map.offset = f;
    }

    pub fn get_slot_sub_offset(&self, slot_id: i32, sub: i32) -> f32 {
        if slot_id >= self.nslots() || slot_id < 0 || sub >= PER_SLOT as i32 || sub < 0 {
            return 0.0;
        }
        self.slots[slot_id as usize].automations[sub as usize].map.offset
    }

    /// `setName`
    pub fn set_name(&mut self, slot_id: i32, name: &str) {
        if slot_id >= self.nslots() || slot_id < 0 {
            return;
        }
        set_cstr(&mut self.slots[slot_id as usize].name, name, NAME_LEN);
        self.damaged = true;
    }

    /// `free_slot`: the first unused slot, or -1.
    pub fn free_slot(&self) -> i32 {
        self.slots.iter().position(|s| !s.used).map_or(-1, |i| i as i32)
    }

    /// `handleMidi`: a controller drives the slots bound to it, or is
    /// learned by the slot first in the learn queue. Returns true if a
    /// bound slot took it (the master passes it on either way).
    pub fn handle_midi(&mut self, channel: i32, type_: i32, val: i32, backend: Backend) -> bool {
        let mut is_nrpn = false;
        let mut par_id = 0;
        if type_ == C_DATAENTRYHI || type_ == C_DATAENTRYLO || type_ == C_NRPNHI || type_ == C_NRPNLO {
            self.setparameternumber(type_, val);
            if let Some((parhi, parlo, valhi, vallo)) = self.getnrpn() {
                is_nrpn = true;
                par_id = (parhi << 7) + parlo;
                let value = (valhi << 7) + vallo;
                let mut bound = false;
                for i in 0..self.nslots() {
                    if self.slots[i as usize].midi_nrpn == par_id {
                        bound = true;
                        self.set_slot(i, (value as f64 / 16383.0) as f32, backend);
                    }
                }
                if bound {
                    return true;
                }
            }
        } else {
            par_id = channel * 128 + type_;
            let mut bound = false;
            for i in 0..self.nslots() {
                if self.slots[i as usize].midi_cc == par_id {
                    bound = true;
                    self.set_slot(i, (val as f64 / 127.0) as f32, backend);
                }
            }
            if bound {
                return true;
            }
        }

        // No bound controller: perhaps one is being learned.
        for i in 0..self.nslots() {
            if self.slots[i as usize].learning == 1 {
                let s = &mut self.slots[i as usize];
                s.learning = -1;
                if is_nrpn {
                    s.midi_nrpn = par_id;
                } else {
                    s.midi_cc = par_id;
                }
                for s in &mut self.slots {
                    if s.learning > 1 {
                        s.learning -= 1;
                    }
                }
                self.learn_queue_len -= 1;
                self.set_slot(i, (val as f64 / 127.0) as f32, backend);
                self.damaged = true;
                break;
            }
        }
        false
    }

    fn getnrpn(&self) -> Option<(i32, i32, i32, i32)> {
        let n = self.nrpn;
        if n.parhi < 0 || n.parlo < 0 || n.valhi < 0 || n.vallo < 0 {
            return None;
        }
        Some((n.parhi, n.parlo, n.valhi, n.vallo))
    }

    fn setparameternumber(&mut self, type_: i32, value: i32) {
        let n = &mut self.nrpn;
        match type_ {
            C_NRPNHI => {
                n.parhi = value;
                n.valhi = -1;
                n.vallo = -1;
            }
            C_NRPNLO => {
                n.parlo = value;
                n.valhi = -1;
                n.vallo = -1;
            }
            C_DATAENTRYHI if n.parhi >= 0 && n.parlo >= 0 => n.valhi = value,
            C_DATAENTRYLO if n.parhi >= 0 && n.parlo >= 0 => n.vallo = value,
            _ => {}
        }
    }

    // XML

    /// `Master::saveAutomation`
    pub fn add2_xml(&self, xml: &mut XmlWrapper) {
        xml.beginbranch("automation");
        let mut metadata = XmlNode::new("mgr-info");
        metadata.set_attr("nslots", &NSLOTS.to_string());
        metadata.set_attr("nautomations", &PER_SLOT.to_string());
        metadata.set_attr("ncontrol", &NCONTROL.to_string());
        xml.add(metadata);
        for (i, slot) in self.slots.iter().enumerate() {
            if !slot.used {
                continue;
            }
            xml.beginbranch_id("slot", i as i32);
            let mut params = XmlNode::new("params");
            params.set_attr("midi-cc", &slot.midi_cc.to_string());
            params.set_attr("name", &slot.name);
            xml.add(params);
            for (j, au) in slot.automations.iter().enumerate() {
                if !au.used {
                    continue;
                }
                xml.beginbranch_id("automation", j as i32);
                let mut automation = XmlNode::new("params");
                automation.set_attr("path", &au.param_path);
                let mut mapping = XmlNode::new("mapping");
                mapping.set_attr("gain", &to_s(au.map.gain));
                mapping.set_attr("offset", &to_s(au.map.offset));
                xml.add(automation);
                xml.add(mapping);
                xml.endbranch();
            }
            xml.endbranch();
        }
        xml.endbranch();
    }

    /// `Master::loadAutomation`. Each stored binding goes through
    /// `createBinding`, which takes the slot's first free binding; the gain
    /// and offset are then written to the stored index, as Zyn does.
    pub fn getfrom_xml(&mut self, xml: &mut XmlWrapper, lookup: MetaLookup) {
        for i in 0..self.nslots() {
            self.clear_slot(i);
        }
        if !xml.enterbranch("automation") {
            return;
        }
        for i in 0..NSLOTS {
            if !xml.enterbranch_id("slot", i as i32) {
                continue;
            }
            for j in 0..PER_SLOT {
                if !xml.enterbranch_id("automation", j as i32) {
                    continue;
                }
                let mut gain = 1.0f32;
                let mut offset = 0.0f32;
                let mut path = String::new();
                for node in xml.get_branch() {
                    if node.name == "params" {
                        path = node.attr("path").unwrap_or("").to_string();
                    } else if node.name == "mapping" {
                        gain = atof(node.attr("gain").unwrap_or("")) as f32;
                        offset = atof(node.attr("offset").unwrap_or("")) as f32;
                    }
                }
                self.create_binding(i, &path, false, lookup);
                self.set_slot_sub_gain(i as i32, j as i32, gain);
                self.set_slot_sub_offset(i as i32, j as i32, offset);
                self.update_mapping(i as i32, j as i32);
                xml.exitbranch();
            }
            for node in xml.get_branch() {
                if node.name == "params" {
                    self.slots[i].midi_cc = atoi(node.attr("midi-cc").unwrap_or(""));
                    let name = node.attr("name").unwrap_or("");
                    if !name.is_empty() {
                        set_cstr(&mut self.slots[i].name, name, NAME_LEN);
                    }
                }
            }
            xml.exitbranch();
        }
        xml.exitbranch();
    }

    // Ports

    /// Walks the `automate/` ports for the schema, as Zyn lists them.
    pub fn walk(prefix: &str, f: &mut dyn FnMut(&str, &Meta)) {
        for (path, m) in port_metas() {
            f(&format!("{prefix}/{path}"), &m);
        }
    }

    /// Reads an `automate/` port (`path` below `automate/`).
    pub fn get_port(&self, path: &str) -> Option<Value> {
        let p = parse(path)?;
        let n = self.nslots();
        Some(match p {
            Port::ActiveSlot => Value::I(self.active_slot),
            Port::LearnNewSlot | Port::LearnSameSlot | Port::Clear => return None,
            Port::Slot(s, sp) if (s as i32) < n => {
                let slot = &self.slots[s];
                match sp {
                    SlotPort::Value => Value::F(self.get_slot(s as i32)),
                    SlotPort::Name => Value::S(slot.name.clone()),
                    SlotPort::MidiCc => Value::I(slot.midi_cc),
                    SlotPort::MidiNrpn => Value::I(slot.midi_nrpn),
                    SlotPort::Active => Value::T(slot.active),
                    SlotPort::Learning => Value::I(slot.learning),
                    SlotPort::Clear => return None,
                    SlotPort::Param(j, pp) => {
                        let au = &slot.automations[j];
                        match pp {
                            ParamPort::Used => Value::T(au.used),
                            ParamPort::Active => Value::T(au.active),
                            ParamPort::Path => Value::S(au.param_path.clone()),
                            ParamPort::Offset => Value::F(self.get_slot_sub_offset(s as i32, j as i32)),
                            ParamPort::Gain => Value::F(self.get_slot_sub_gain(s as i32, j as i32)),
                            ParamPort::Clear => return None,
                        }
                    }
                }
            }
            Port::Slot(..) => return None,
        })
    }

    /// The metadata of an `automate/` port.
    pub fn port_meta(path: &str) -> Option<Meta> {
        let key = match parse(path)? {
            Port::ActiveSlot => "active-slot".to_string(),
            Port::LearnNewSlot | Port::LearnSameSlot | Port::Clear => return None,
            Port::Slot(_, SlotPort::Clear | SlotPort::Param(_, ParamPort::Clear)) => return None,
            Port::Slot(_, SlotPort::Param(_, pp)) => format!("slot[0,15]/param[0,3]/{}", pp.name()),
            Port::Slot(_, sp) => format!("slot[0,15]/{}", sp.name()),
        };
        port_metas().into_iter().find(|(p, _)| *p == key).map(|(_, m)| m)
    }

    /// Writes an `automate/` port as Zyn's callbacks do: each takes only
    /// its own argument type; `used` and `learning` are read-only. Returns
    /// false if there is no such port.
    pub fn set_port(&mut self, path: &str, v: Value, lookup: MetaLookup, backend: Backend) -> bool {
        let Some(p) = parse(path) else {
            return false;
        };
        match p {
            Port::ActiveSlot => {
                if let Value::I(i) = v {
                    self.active_slot = i;
                }
            }
            Port::LearnNewSlot => {
                if let Value::S(path) = &v {
                    let free = self.free_slot();
                    if free >= 0 {
                        self.create_binding(free as usize, path, true, lookup);
                        self.active_slot = free;
                    }
                }
            }
            Port::LearnSameSlot => {
                if let Value::S(path) = &v
                    && self.active_slot >= 0
                    && self.active_slot < self.nslots()
                {
                    self.create_binding(self.active_slot as usize, path, true, lookup);
                }
            }
            Port::Clear => {
                for i in 0..self.nslots() {
                    self.clear_slot(i);
                }
            }
            Port::Slot(s, sp) => {
                if s as i32 >= self.nslots() {
                    return false;
                }
                let si = s as i32;
                match sp {
                    SlotPort::Value => {
                        if let Value::F(f) = v {
                            self.set_slot(si, f, backend);
                        }
                    }
                    SlotPort::Name => {
                        if let Value::S(name) = &v {
                            self.set_name(si, name);
                        }
                    }
                    SlotPort::MidiCc => self.slots[s].midi_cc = arg_i(&v),
                    SlotPort::MidiNrpn => self.slots[s].midi_nrpn = arg_i(&v),
                    SlotPort::Active => self.slots[s].active = v.as_t(),
                    SlotPort::Learning => {}
                    SlotPort::Clear => self.clear_slot(si),
                    SlotPort::Param(j, pp) => {
                        let ji = j as i32;
                        match pp {
                            ParamPort::Used => {}
                            ParamPort::Clear => self.clear_slot_sub(si, ji),
                            ParamPort::Active => self.slots[s].automations[j].active = v.as_t(),
                            ParamPort::Path => {
                                if let Value::S(path) = &v {
                                    self.set_slot_sub_path(si, ji, path, lookup);
                                    self.update_mapping(si, ji);
                                }
                            }
                            ParamPort::Offset => {
                                if let Value::F(f) = v {
                                    self.set_slot_sub_offset(si, ji, f);
                                    self.update_mapping(si, ji);
                                }
                            }
                            ParamPort::Gain => {
                                if let Value::F(f) = v {
                                    self.set_slot_sub_gain(si, ji, f);
                                    self.update_mapping(si, ji);
                                }
                            }
                        }
                    }
                }
            }
        }
        true
    }
}

/// `rtosc_argument(msg, 0).i` for the ports that read any argument as an
/// int: a float's bits are read as they are.
fn arg_i(v: &Value) -> i32 {
    match v {
        Value::F(f) => f.to_bits() as i32,
        v => v.as_i(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ParamPort {
    Used,
    Active,
    Path,
    Offset,
    Gain,
    /// `clear:`
    Clear,
}

impl ParamPort {
    fn name(self) -> &'static str {
        match self {
            ParamPort::Used => "used",
            ParamPort::Active => "active",
            ParamPort::Path => "path",
            ParamPort::Offset => "mapping/offset",
            ParamPort::Gain => "mapping/gain",
            ParamPort::Clear => "clear",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SlotPort {
    Value,
    Name,
    MidiCc,
    MidiNrpn,
    Active,
    Learning,
    /// `clear:`
    Clear,
    Param(usize, ParamPort),
}

impl SlotPort {
    fn name(self) -> &'static str {
        match self {
            SlotPort::Value => "value",
            SlotPort::Name => "name",
            SlotPort::MidiCc => "midi-cc",
            SlotPort::MidiNrpn => "midi-nrpn",
            SlotPort::Active => "active",
            SlotPort::Learning => "learning",
            SlotPort::Clear => "clear",
            SlotPort::Param(..) => "param",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Port {
    ActiveSlot,
    /// `learn-binding-new-slot:s`
    LearnNewSlot,
    /// `learn-binding-same-slot:s`
    LearnSameSlot,
    /// `clear`: every slot.
    Clear,
    Slot(usize, SlotPort),
}

/// `name12` with `12 < n`.
fn indexed(seg: &str, name: &str, n: usize) -> Option<usize> {
    let t = seg.strip_prefix(name)?;
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let i: usize = t.parse().ok()?;
    (i < n).then_some(i)
}

fn parse(path: &str) -> Option<Port> {
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match segs.as_slice() {
        ["active-slot"] => Some(Port::ActiveSlot),
        ["learn-binding-new-slot"] => Some(Port::LearnNewSlot),
        ["learn-binding-same-slot"] => Some(Port::LearnSameSlot),
        ["clear"] => Some(Port::Clear),
        [slot, rest @ ..] => {
            let s = indexed(slot, "slot", NSLOTS)?;
            let sp = match rest {
                ["value"] => SlotPort::Value,
                ["name"] => SlotPort::Name,
                ["midi-cc"] => SlotPort::MidiCc,
                ["midi-nrpn"] => SlotPort::MidiNrpn,
                ["active"] => SlotPort::Active,
                ["learning"] => SlotPort::Learning,
                ["clear"] => SlotPort::Clear,
                [param, tail @ ..] => {
                    let j = indexed(param, "param", PER_SLOT)?;
                    let pp = match tail {
                        ["used"] => ParamPort::Used,
                        ["active"] => ParamPort::Active,
                        ["path"] => ParamPort::Path,
                        ["mapping", "offset"] => ParamPort::Offset,
                        ["mapping", "gain"] => ParamPort::Gain,
                        ["clear"] => ParamPort::Clear,
                        _ => return None,
                    };
                    SlotPort::Param(j, pp)
                }
                _ => return None,
            };
            Some(Port::Slot(s, sp))
        }
        _ => None,
    }
}

/// The `automate/` parameter ports with Zyn's metadata, paths relative to
/// `automate/` and written as the schema writes them.
fn port_metas() -> Vec<(&'static str, Meta)> {
    vec![
        ("active-slot", port_meta!("active-slot", Kind::I, min = -1, max = 16, doc = "Active Slot for macro learning")),
        (
            "slot[0,15]/value",
            port_meta!("value", Kind::F, scale = "linear", min = 0, max = 1, default = "0.",
                doc = "Access current value in slot 'i' (0..1)"),
        ),
        ("slot[0,15]/name", port_meta!("name", Kind::S, doc = "Access name of automation slot")),
        ("slot[0,15]/midi-cc", port_meta!("midi-cc", Kind::I, default = "-1", doc = "Access assigned midi CC slot")),
        (
            "slot[0,15]/midi-nrpn",
            port_meta!("midi-nrpn", Kind::I, default = "-1", doc = "Access assigned midi NRPN slot"),
        ),
        ("slot[0,15]/active", port_meta!("active", Kind::T, default = "false", doc = "If Slot is enabled")),
        (
            "slot[0,15]/learning",
            port_meta!("learning", Kind::I, default = "-1", doc = "If slot is trying to find a midi learn binding"),
        ),
        (
            "slot[0,15]/param[0,3]/used",
            port_meta!("used", Kind::T, doc = "If automation is assigned to anything"),
        ),
        (
            "slot[0,15]/param[0,3]/active",
            port_meta!("active", Kind::T, doc = "If automation is being actively used"),
        ),
        ("slot[0,15]/param[0,3]/path", port_meta!("path", Kind::S, doc = "Path of parameter")),
        (
            "slot[0,15]/param[0,3]/mapping/offset",
            port_meta!("offset", Kind::F, short = "off", unit = "percent", scale = "linear", min = -50, max = 50,
                default = "0.0"),
        ),
        (
            "slot[0,15]/param[0,3]/mapping/gain",
            port_meta!("gain", Kind::F, short = "gain", unit = "percent", scale = "linear", min = -200, max = 200,
                default = "100.0"),
        ),
    ]
}

/// `to_s(float)`: `std::stringstream << value`, which prints like `%g`.
pub fn to_s(v: f32) -> String {
    let v = v as f64;
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".into()
        } else if v > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    // %g with precision 6: the exponent of the value rounded to 6 digits.
    let e = format!("{v:.5e}");
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if !(-4..6).contains(&exp) {
        let mant = trim_zeros(mant);
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{mant}e{sign}{:02}", exp.abs())
    } else {
        let decimals = (5 - exp).max(0) as usize;
        trim_zeros(&format!("{v:.decimals$}")).to_string()
    }
}

fn trim_zeros(s: &str) -> &str {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s }
}

/// C's `atof`: the longest decimal prefix, 0 if there is none.
pub fn atof(s: &str) -> f64 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let mut digits = false;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits = true;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits = true;
        }
    }
    if !digits {
        return 0.0;
    }
    let mut end = i;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        if j < b.len() && b[j].is_ascii_digit() {
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            end = j;
        }
    }
    s[..end].parse().unwrap_or(0.0)
}

/// C's `atoi`.
pub fn atoi(s: &str) -> i32 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return 0;
    }
    s[..i].parse::<i64>().map_or(0, |v| v as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_s_is_percent_g() {
        assert_eq!(to_s(100.0), "100");
        assert_eq!(to_s(0.0), "0");
        assert_eq!(to_s(-12.5), "-12.5");
        assert_eq!(to_s(1.0 / 3.0), "0.333333");
        assert_eq!(to_s(1234567.0), "1.23457e+06");
        assert_eq!(to_s(0.0001), "0.0001");
        assert_eq!(to_s(0.00001), "1e-05");
        assert_eq!(to_s(150.0), "150");
    }

    #[test]
    fn atof_atoi_take_a_prefix() {
        assert_eq!(atof("100"), 100.0);
        assert_eq!(atof(" -2.5e1x"), -25.0);
        assert_eq!(atof("abc"), 0.0);
        assert_eq!(atof("1e"), 1.0);
        assert_eq!(atoi("-1"), -1);
        assert_eq!(atoi("12ab"), 12);
        assert_eq!(atoi(""), 0);
    }
}
