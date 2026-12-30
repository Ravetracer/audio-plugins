//! The editor. The `.slint` files in `ui/` draw; the [`Model`] here answers
//! them, lives as long as the window and runs on the window's thread.

mod files;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use aura::EditorBridge;
use aura::prelude::*;
use harpulse_engine::patterns::PATTERNS;
use harpulse_engine::seq::{self, Mode};
use harpulse_engine::tables::{OCTAVES, SCALE_CUSTOM, note_name};
use harpulse_engine::{BARS, MAX_NOTES};
use slint::{Color, ComponentHandle, Model as _, ModelRc, SharedString, VecModel, Weak};

use crate::product;
use crate::scene::Scene;
use crate::bank::{self, Slot, Step};
use crate::{paint, scene};
use crate::library::{self, Entry as LibEntry, Source};
use crate::params::{PluginParams, bar_id, bar_of, entries, id, info, infos, is_prop, octave, prop};
use crate::settings::{self, Settings, write_file};
use crate::shared::{LOOKS, Look, PresetInfo, Snapshot, step_back};
use crate::state;
use crate::window::Zoom;
use files::{Dialog, Purpose};

#[allow(clippy::all, clippy::pedantic)]
pub mod ui {
    slint::include_modules!();
}
pub use ui::AppWindow;
use ui::{
    Api, Entry, FileRow, Files, Library, LookRow, Menu, PatternView, PianoKey, Picker, Popup, PresetRow,
    Theme, View, Words,
};

type Bridge = Option<Arc<dyn EditorBridge>>;


pub fn build(params: &Arc<PluginParams>, bridge: Bridge, zoom: Zoom) -> AppWindow {
    let ui = AppWindow::new().expect("the editor's window");
    let api = ui.global::<Api>();
    let view = ui.global::<View>();
    api.set_version(env!("CARGO_PKG_VERSION").into());
    ui.global::<Words>().set_name(product::NAME.into());

    // What bindings read. No model here: they run while it is at work.
    let p = Arc::clone(params);
    api.on_norm(move |id, _| {
        let id = id.cast_unsigned();
        if is_prop(id) {
            return to_f32(info(id).map_or(0.0, |i| i.range.normalize(prop::value(&p, id))));
        }
        to_f32(p.get_normalized(id).unwrap_or(0.0))
    });
    let p = Arc::clone(params);
    api.on_text(move |id, _| {
        let id = id.cast_unsigned();
        if is_prop(id) {
            return prop::text(&p, id).into();
        }
        p.format_value(id, p.get_plain(id).unwrap_or(0.0)).unwrap_or_default().into()
    });
    let p = Arc::clone(params);
    api.on_on(move |id, _| {
        let id = id.cast_unsigned();
        (if is_prop(id) { prop::value(&p, id) } else { p.get_plain(id).unwrap_or(0.0) }) > 0.5
    });
    let p = Arc::clone(params);
    api.on_marks(move |id, _| {
        let id = id.cast_unsigned();
        let doc = p.shared.doc();
        let flag = |on: bool, bit: i32| if on { bit } else { 0 };
        flag(doc.randomize.contains(&id), 1)
            | flag(doc.keep.contains(&id), 2)
            | flag(p.shared.cc.iter().any(|c| c.load(Relaxed) == id), 4)
            | flag(p.shared.learn.load(Relaxed) == id, 8)
    });

    let m = Rc::new(RefCell::new(Model::new(&ui, params, bridge, zoom)));
    macro_rules! on {
        ($g:expr, $cb:ident, |$m:ident $(, $a:ident)*| $body:expr) => {{
            let model = Rc::clone(&m);
            $g.$cb(move |$($a),*| {
                // A callback out of a callback finds the model busy; there is
                // none that matters, and none may take the host down.
                if let Ok(mut $m) = model.try_borrow_mut() { $body; }
            });
        }};
    }
    on!(ui, on_tick, |m| m.tick());
    on!(api, on_begin, |m, id| m.begin(id.cast_unsigned()));
    on!(api, on_drag, |m, id, by| m.drag(id.cast_unsigned(), by));
    on!(api, on_end, |m, id| m.end(id.cast_unsigned()));
    on!(api, on_step, |m, id, by, fine| m.step(id.cast_unsigned(), by, fine));
    on!(api, on_toggle, |m, id| m.toggle(id.cast_unsigned()));
    on!(api, on_random, |m, id| m.edit(|m| m.roll(id.cast_unsigned())));
    on!(api, on_enter, |m, id, text| m.enter(id.cast_unsigned(), &text));
    on!(api, on_open_list, |m, id, x, y| m.open_list(id.cast_unsigned(), x, y));
    on!(api, on_open_menu, |m, id, x, y| m.open_menu(id.cast_unsigned(), x, y));
    on!(api, on_cmd, |m, c| m.cmd(&c));
    on!(api, on_cmd_n, |m, c, n| m.cmd_n(&c, usize::try_from(n).unwrap_or(0)));
    on!(api, on_set_text, |m, what, t| m.set_text(&what, &t));
    on!(api, on_press, |m, x, y, shift| scene::press(&mut m, x, y, shift));
    on!(api, on_move_to, |m, x, y, shift| scene::move_to(&mut m, x, y, shift));
    on!(api, on_release, |m| scene::release(&mut m));
    on!(api, on_pluck, |m, x, y| scene::pluck(&mut m, x, y));
    on!(api, on_key_at, |m, x, y| m.key_at(x, y));
    on!(api, on_key_up, |m| m.keys_up());
    on!(api, on_drag_out, |m| m.drag_out());
    on!(api, on_resize, |m, x, y| m.resize(x, y));
    on!(api, on_resize_end, |m| m.resize_end());
    on!(ui.global::<Popup>(), on_pick, |m, n| m.pick(usize::try_from(n).unwrap_or(0)));
    on!(ui.global::<Popup>(), on_include, |m, n| m.include(usize::try_from(n).unwrap_or(0)));
    on!(ui.global::<Menu>(), on_pick, |m, n| m.menu_pick(usize::try_from(n).unwrap_or(0)));
    on!(ui.global::<Picker>(), on_square, |m, s, v| m.pick_colour(None, Some((s, v))));
    on!(ui.global::<Picker>(), on_strip, |m, h| m.pick_colour(Some(h), None));

    let model = m.borrow();
    model.scene.attach(&ui);
    view.set_patterns(ModelRc::from(Rc::clone(&model.patterns)));
    view.set_scale_keys(ModelRc::from(Rc::clone(&model.scale_keys)));
    view.set_white_keys(ModelRc::from(Rc::clone(&model.white)));
    view.set_black_keys(ModelRc::from(Rc::clone(&model.black)));
    drop(model);
    m.borrow_mut().settings_changed();
    ui
}

#[allow(clippy::cast_possible_truncation)]
pub fn to_f32(v: f64) -> f32 {
    v as f32
}

pub fn colour(c: u32) -> Color {
    Color::from_argb_encoded(0xFF00_0000 | c)
}

/// Brings a list up to date touching only what changed.
pub fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, new: Vec<T>) {
    if model.row_count() != new.len() {
        model.set_vec(new);
        return;
    }
    for (i, v) in new.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&v) {
            model.set_row_data(i, v);
        }
    }
}

pub struct Rng(u64);

impl Rng {
    pub fn new() -> Self {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Self(t | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    pub fn below(&mut self, n: usize) -> usize {
        #[allow(clippy::cast_possible_truncation)]
        let v = self.next() as usize;
        v % n.max(1)
    }
}

#[derive(Clone, Copy)]
enum Action {
    Reset,
    Learn,
    Forget,
    Dice,
    Keep,
}

/// What the values were when a knob was taken.
pub struct Grab {
    id: u32,
    from: f64,
    before: Step,
}

/// What there is to draw.
pub struct Frame<'a> {
    pub settings: &'a seq::Settings,
    pub count: usize,
    /// Turns.
    pub phase: f64,
    pub look: Look,
    /// How lately each note and each bar played, 1 at the moment it does.
    pub glow: &'a [f32],
    pub bar_glow: &'a [f32],
    #[allow(dead_code)]
    pub selected: u128,
    pub show: &'a Settings,
    pub p: &'a PluginParams,
    #[allow(dead_code)]
    pub dt: f64,
}

pub struct Model {
    ui: Weak<AppWindow>,
    pub p: Arc<PluginParams>,
    bridge: Bridge,
    zoom: Zoom,
    wanted_zoom: Option<f64>,
    settings: Settings,
    pub rng: Rng,

    /// What the plugin shows of its notes, and what is done to it there.
    pub scene: Scene,
    patterns: Rc<VecModel<PatternView>>,
    scale_keys: Rc<VecModel<bool>>,
    white: Rc<VecModel<PianoKey>>,
    black: Rc<VecModel<PianoKey>>,

    serial: i32,
    values: Vec<f64>,
    loaded: u32,
    look: Option<Look>,
    phase: f64,
    last: Instant,
    fired: [u32; MAX_NOTES],
    glow: [f32; MAX_NOTES],
    bar_fired: [u32; BARS],
    bar_glow: [f32; BARS],

    pub selected: u128,
    pinned: bool,
    /// The pattern last seen playing.
    pattern: usize,
    /// The audio thread's blocks, and when there was a new one.
    blocks: (u32, Instant),
    learned: u32,
    /// The pattern last copied, should the file it goes to not work.
    copied: Option<Slot>,
    grab: Option<Grab>,
    list: Option<(u32, Vec<f64>)>,
    menu: Option<(u32, Vec<Action>)>,
    /// The colour picker: which colour, and where it stands.
    picker: Option<(usize, (f32, f32, f32))>,
    /// Colours the look dice leave alone.
    look_dice: [bool; 4],
    message_until: Option<Instant>,

    library: Vec<LibEntry>,
    shown: Vec<usize>,
    authors: Vec<String>,
    author: usize,
    only_favourites: bool,
    /// Which mode's presets are listed.
    only_mode: Option<Mode>,
    search: String,
    chosen: Option<usize>,
    /// The library key of the preset last loaded, for the arrows.
    current: Option<String>,
    dialog: Option<Dialog>,
    /// The panel to go back to when the file dialog closes.
    back_to: String,
    last_dir: PathBuf,
}

impl Model {
    fn new(ui: &AppWindow, p: &Arc<PluginParams>, bridge: Bridge, zoom: Zoom) -> Self {
        let settings = settings::load();
        let shared = &p.shared;
        Self {
            ui: ui.as_weak(),
            p: Arc::clone(p),
            bridge,
            zoom,
            wanted_zoom: None,
            settings,
            rng: Rng::new(),
            scene: Scene::default(),
            patterns: Rc::default(),
            scale_keys: Rc::default(),
            white: Rc::default(),
            black: Rc::default(),
            serial: 1,
            values: Vec::new(),
            loaded: shared.loaded.load(Relaxed),
            look: None,
            phase: shared.phase(),
            last: Instant::now(),
            // Notes that played while the window was shut do not flash now.
            fired: std::array::from_fn(|i| shared.fired[i].load(Relaxed)),
            glow: [0.0; MAX_NOTES],
            bar_fired: std::array::from_fn(|i| shared.bar_fired[i].load(Relaxed)),
            bar_glow: [0.0; BARS],
            selected: 0,
            pinned: false,
            pattern: shared.current(),
            blocks: (shared.blocks.load(Relaxed), Instant::now()),
            learned: shared.learned.load(Relaxed),
            copied: None,
            grab: None,
            list: None,
            menu: None,
            picker: None,
            look_dice: [true; 4],
            message_until: None,
            library: Vec::new(),
            shown: Vec::new(),
            authors: Vec::new(),
            author: 0,
            only_favourites: false,
            only_mode: None,
            search: String::new(),
            chosen: None,
            current: None,
            dialog: None,
            back_to: String::new(),
            last_dir: files::home(),
        }
    }

    pub fn with(&self, f: impl FnOnce(&AppWindow)) {
        if let Some(ui) = self.ui.upgrade() {
            f(&ui);
        }
    }

    pub fn say(&mut self, text: &str) {
        self.with(|ui| ui.global::<View>().set_message(text.into()));
        self.message_until = Some(Instant::now() + std::time::Duration::from_millis(3200));
    }

    fn bump(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.with(|ui| ui.global::<Api>().set_serial(self.serial));
    }

    // ---- parameters --------------------------------------------------------

    pub fn get(&self, id: u32) -> f64 {
        if is_prop(id) {
            return prop::value(&self.p, id);
        }
        self.p.get_plain(id).unwrap_or(0.0)
    }

    pub fn is_on(&self, id: u32) -> bool {
        self.get(id) > 0.5
    }

    fn send(&self, id: u32, norm: f64) {
        match &self.bridge {
            Some(b) => b.set_param(id, norm),
            None => self.p.set_normalized(id, norm),
        }
    }

    pub fn gesture(&self, id: u32, start: bool) {
        if let Some(b) = &self.bridge
            && !is_prop(id)
        {
            if start { b.begin_edit(id) } else { b.end_edit(id) }
        }
    }

    /// Sets a value without a gesture of its own, and what hangs on it.
    pub fn put(&mut self, id: u32, v: f64) {
        let Some(i) = info(id) else { return };
        let v = v.clamp(i.range.min(), i.range.max());
        if is_prop(id) {
            prop::put(&self.p, id, v);
            if id == bank::prop::NOTE {
                // Not something an undo brings back, so nobody else tells the host.
                self.touch();
            }
            return;
        }
        if id == id::NOTE_MIN || id == id::NOTE_MAX {
            let other = if id == id::NOTE_MIN { id::NOTE_MAX } else { id::NOTE_MIN };
            let (now, o) = (self.get(id).round(), self.get(other).round());
            let mut v = v.round();
            let moved = if self.is_on(id::LINK_RANGE) {
                // The distance stays, so both stop where one does.
                let by = (v - now).clamp(-now.min(o), 127.0 - now.max(o));
                v = now + by;
                o + by
            } else if id == id::NOTE_MIN {
                o.max(v)
            } else {
                o.min(v)
            };
            self.send(id, i.range.normalize(v));
            if moved.to_bits() != o.to_bits() {
                self.gesture(other, true);
                self.send(other, i.range.normalize(moved));
                self.gesture(other, false);
            }
            return;
        }
        if (id == id::VEL_MIN && v > self.get(id::VEL_MAX)) || (id == id::VEL_MAX && v < self.get(id::VEL_MIN)) {
            let other = id::VEL_MIN + id::VEL_MAX - id;
            self.gesture(other, true);
            self.send(other, i.range.normalize(v));
            self.gesture(other, false);
        }
        scene::before(&self.p, id, v);
        self.send(id, i.range.normalize(v));
    }

    pub fn set(&mut self, id: u32, v: f64) {
        self.gesture(id, true);
        self.put(id, v);
        self.gesture(id, false);
    }

    /// Runs a change as one undo step.
    pub fn edit(&mut self, f: impl FnOnce(&mut Self)) {
        let before = bank::here(&self.p);
        f(self);
        self.done(before);
    }

    /// How things are where a setting belongs: in the pattern that plays, or the one that
    /// is marked.
    fn before(&self, id: u32) -> Step {
        if bank::is_ours(id) { bank::at(&self.p, self.p.shared.marked()) } else { bank::here(&self.p) }
    }

    /// Sets a value as one undo step.
    fn set_alone(&mut self, id: u32, v: f64) {
        let before = self.before(id);
        self.set(id, v);
        self.done(before);
    }

    pub fn done(&mut self, before: Step) {
        if before.now(&self.p) != before {
            self.p.shared.doc().checkpoint(before);
            self.touch();
        }
        self.bump();
    }

    /// Tells the host that there is something to save.
    fn touch(&mut self) {
        let n = (self.get(id::REVISION) + 1.0) % 1e6;
        self.set(id::REVISION, n);
    }

    fn apply(&mut self, s: &Snapshot) {
        state::apply(&self.p, s);
        self.rescan();
    }

    fn rescan(&mut self) {
        if let Some(b) = &self.bridge {
            b.request_param_rescan();
        }
        self.touch();
        self.bump();
    }

    pub fn begin(&mut self, id: u32) {
        let from = info(id).map_or(0.0, |i| i.range.normalize(self.get(id)));
        self.grab = Some(Grab { id, from, before: self.before(id) });
        self.gesture(id, true);
    }

    fn drag(&mut self, id: u32, by: f32) {
        if let (Some(g), Some(i)) = (&self.grab, info(id))
            && g.id == id
        {
            let v = i.range.denormalize((g.from + f64::from(by)).clamp(0.0, 1.0));
            self.put(id, v);
        }
    }

    pub fn end(&mut self, id: u32) {
        self.gesture(id, false);
        if let Some(g) = self.grab.take() {
            self.done(g.before);
        }
    }

    /// One step of the scroll wheel: a hundredth of a number's range, or with
    /// `fine` a tenth of that.
    pub fn step(&mut self, id: u32, by: i32, fine: bool) {
        let Some(i) = info(id) else { return };
        let by = f64::from(by);
        let v = if bar_of(id::BAR_OCTAVE, id).is_some() {
            f64::from(octave(self.get(id))) + 12.0 * by
        } else if i.kind == ParamValueKind::Float {
            i.range.denormalize((i.range.normalize(self.get(id)) + if fine { 0.001 } else { 0.01 } * by).clamp(0.0, 1.0))
        } else {
            self.get(id).round() + by
        };
        self.set_alone(id, v);
    }

    pub fn toggle(&mut self, id: u32) {
        let v = if self.is_on(id) { 0.0 } else { 1.0 };
        self.set_alone(id, v);
    }

    pub fn enter(&mut self, id: u32, text: &str) {
        let v = if is_prop(id) { prop::parse(id, text) } else { self.p.parse_value(id, text) };
        match v.filter(|v| v.is_finite()) {
            Some(v) => self.set_alone(id, v),
            None => self.say(&format!("\u{201C}{text}\u{201D} is not a value for this")),
        }
    }

    /// Rolls the dice for one parameter: anything a list allows, and for a
    /// number the part of its range that makes music.
    fn roll(&mut self, id: u32) {
        let Some(i) = info(id) else { return };
        let list = entries(&self.p, id);
        if !list.is_empty() {
            let doc = self.p.shared.doc();
            let out = doc.excluded.get(&id);
            let pool = bar_of(id::BAR_OCTAVE, id).map(|b| self.p.shared.octave_pool(b));
            let open: Vec<f64> = list
                .iter()
                .enumerate()
                .filter(|(n, _)| match pool {
                    Some(p) => p & (1 << n) != 0,
                    None => out.is_none_or(|o| !o.contains(n)) && !(id == id::SCALE && *n == SCALE_CUSTOM),
                })
                .map(|(_, e)| e.0)
                .collect();
            drop(doc);
            if !open.is_empty() {
                let v = open[self.rng.below(open.len())];
                self.set(id, v);
            }
            return;
        }
        let r = &mut self.rng;
        let v = match id {
            id::COUNT => r.range(5.0, 49.0).floor(),
            id::SECONDS => i.range.denormalize(r.range(0.25, 0.75)),
            id::PROBABILITY => r.range(40.0, 100.0),
            id::SPEED => r.range(-0.4, 0.4),
            id::TEMPO => r.range(70.0, 170.0).round(),
            id::NOTE_MIN => r.range(30.0, 66.0).round(),
            id::NOTE_MAX => r.range(66.0, 103.0).round(),
            id::VEL_MIN => r.range(20.0, 80.0).round(),
            id::VEL_MAX => r.range(80.0, 127.0).round(),
            _ if i.kind == ParamValueKind::Bool => f64::from(u8::from(r.unit() < 0.5)),
            _ => i.range.denormalize(r.unit()),
        };
        self.set(id, v);
    }

    // ---- lists and menus ---------------------------------------------------

    fn open_list(&mut self, id: u32, x: f32, y: f32) {
        let list = entries(&self.p, id);
        let Some(i) = info(id) else { return };
        self.list = Some((id, list.iter().map(|e| e.0).collect()));
        self.with(|ui| {
            let p = ui.global::<Popup>();
            p.set_title(title(i).into());
            p.set_x(x);
            p.set_y(y);
            p.set_dice(!is_prop(id) && id != id::TRANSPOSE && bar_of(id::BAR_CHANNEL, id).is_none());
        });
        self.fill_list();
        self.with(|ui| ui.global::<Popup>().set_open(true));
    }

    fn fill_list(&mut self) {
        let Some((id, _)) = self.list else { return };
        let list = entries(&self.p, id);
        let bar = bar_of(id::BAR_OCTAVE, id);
        let now = if bar.is_some() { f64::from(octave(self.get(id))) } else { self.get(id).round() };
        let doc = self.p.shared.doc();
        let out = doc.excluded.get(&id);
        let rows: Vec<Entry> = list
            .into_iter()
            .enumerate()
            .map(|(n, (v, text))| Entry {
                text: text.into(),
                current: (v - now).abs() < 0.5,
                included: match bar {
                    Some(b) => self.p.shared.octave_pool(b) & (1 << n) != 0,
                    None => out.is_none_or(|o| !o.contains(&n)),
                },
            })
            .collect();
        drop(doc);
        let at = rows.iter().position(|r| r.current).unwrap_or(0);
        self.with(|ui| {
            let p = ui.global::<Popup>();
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            p.set_at(at as i32);
            p.set_entries(ModelRc::new(VecModel::from(rows)));
        });
    }

    fn pick(&mut self, n: usize) {
        if let Some((id, v)) = &self.list
            && let Some(v) = v.get(n).copied()
        {
            let id = *id;
            self.set_alone(id, v);
        }
        self.with(|ui| ui.global::<Popup>().set_open(false));
    }

    /// Whether the dice may choose an entry.
    fn include(&mut self, n: usize) {
        let Some((id, _)) = self.list else { return };
        if let Some(bar) = bar_of(id::BAR_OCTAVE, id) {
            let pool = self.p.shared.octave_pool(bar) ^ (1 << n.min(OCTAVES.len() - 1));
            self.edit(|m| m.p.shared.set_octave_pool(bar, pool));
        } else {
            let mut doc = self.p.shared.doc();
            let out = doc.excluded.entry(id).or_default();
            if !out.remove(&n) {
                out.insert(n);
            }
            drop(doc);
            self.touch();
        }
        self.fill_list();
    }

    fn open_menu(&mut self, id: u32, x: f32, y: f32) {
        let Some(i) = info(id) else { return };
        let shared = &self.p.shared;
        let bound = shared.cc.iter().position(|c| c.load(Relaxed) == id);
        let learning = shared.learn.load(Relaxed) == id;
        let doc = shared.doc();
        let mut rows = vec![(Action::Reset, "Reset to its default".to_owned())];
        if !is_prop(id) {
            rows.push((Action::Learn, if learning { "Stop learning" } else { "Learn a MIDI controller" }.into()));
        }
        if let Some(cc) = bound {
            rows.push((Action::Forget, format!("Forget controller {cc}")));
        }
        if !crate::params::is_session(id) && !is_prop(id) {
            rows.push((
                Action::Dice,
                if doc.randomize.contains(&id) { "Leave out of the big dice" } else { "Add to the big dice" }.into(),
            ));
            rows.push((
                Action::Keep,
                if doc.keep.contains(&id) { "Let presets change it" } else { "Keep when a preset loads" }.into(),
            ));
        }
        drop(doc);
        let names: Vec<SharedString> = rows.iter().map(|r| r.1.as_str().into()).collect();
        self.menu = Some((id, rows.into_iter().map(|r| r.0).collect()));
        self.with(|ui| {
            let m = ui.global::<Menu>();
            m.set_title(title(i).into());
            m.set_x(x);
            m.set_y(y);
            m.set_entries(ModelRc::new(VecModel::from(names)));
            m.set_open(true);
        });
    }

    fn menu_pick(&mut self, n: usize) {
        self.with(|ui| ui.global::<Menu>().set_open(false));
        let Some((id, actions)) = self.menu.take() else { return };
        let Some(action) = actions.get(n).copied() else { return };
        let shared = Arc::clone(&self.p.shared);
        let flip = |set: &mut std::collections::BTreeSet<u32>| {
            if !set.remove(&id) {
                set.insert(id);
            }
        };
        match action {
            Action::Reset => {
                let v = info(id).map_or(0.0, |i| i.default_plain);
                self.set_alone(id, v);
                return;
            }
            Action::Learn => {
                let now = shared.learn.load(Relaxed);
                shared.learn.store(if now == id { 0 } else { id }, Relaxed);
            }
            Action::Forget => {
                for c in &shared.cc {
                    let _ = c.compare_exchange(id, 0, Relaxed, Relaxed);
                }
            }
            Action::Dice => flip(&mut shared.doc().randomize),
            Action::Keep => flip(&mut shared.doc().keep),
        }
        self.touch();
        self.bump();
    }

    // ---- commands ----------------------------------------------------------

    fn cmd(&mut self, c: &str) {
        match c {
            "reset" => {
                let mode = self.p.shared.mode();
                self.edit(|m| m.apply(&Snapshot { mode, ..state::default_snapshot() }));
                self.p.shared.doc().preset = None;
                self.current = None;
                self.selected = 0;
                self.say("This pattern is back to its default. Undo brings it back.");
            }
            "init" => {
                let before = bank::project(&self.p);
                scene::release(self);
                self.grab = None;
                bank::init(&self.p);
                self.done(before);
                self.p.shared.doc().preset = Some(PresetInfo { name: "Init".into(), ..PresetInfo::default() });
                self.current = None;
                self.selected = 0;
                self.rescan();
                self.say("Everything is new, the patterns too. Undo brings it all back.");
            }
            "undo" | "redo" => {
                if step_back(&self.p, c == "redo") {
                    self.rescan();
                }
            }
            "dice" => {
                let ids: Vec<u32> = self.p.shared.doc().randomize.iter().copied().collect();
                if ids.is_empty() {
                    self.say("Nothing is on the big dice. Right-click a control to add it.");
                }
                self.edit(|m| {
                    let mode = m.p.shared.mode();
                    ids.iter().filter(|id| product::plays(mode, **id)).for_each(|id| m.roll(*id));
                    scene::dice(m);
                });
            }
            "prev" => self.neighbour(false),
            "next" => self.neighbour(true),
            "random-preset" => {
                self.scan();
                if !self.library.is_empty() {
                    let n = self.rng.below(self.library.len());
                    self.load_entry(n);
                }
            }
            "browser" => {
                self.scan();
                self.filter();
                self.panel("browser");
            }
            "save-panel" => {
                let info = self.p.shared.doc().preset.clone().unwrap_or_default();
                let author = if self.settings.author.is_empty() { info.author } else { self.settings.author.clone() };
                self.with(|ui| {
                    let l = ui.global::<Library>();
                    l.set_new_name(info.name.into());
                    l.set_new_author(author.into());
                    l.set_new_description(info.description.into());
                });
                self.check_name();
                self.panel("save");
            }
            "save" => self.save(),

            "notes-on" => self.notes(|on, sel, _| on | sel),
            "notes-off" => self.notes(|on, sel, _| on & !sel),
            "notes-flip" => self.notes(|on, sel, _| on ^ sel),
            "notes-random" => self.notes(|on, sel, r| {
                let dice = u128::from(r.next()) | u128::from(r.next()) << 50 | u128::from(r.next()) << 100;
                (on & !sel) | (dice & sel)
            }),
            "notes-alternate" => self.notes(|on, sel, _| (on & !sel) | (sel & 0x5555_5555_5555_5555_5555_5555_5555_5555)),
            "notes-reset" => self.edit(|m| m.p.shared.set_enabled(u128::MAX)),
            "notes-all" => self.selected = if self.selected == 0 { (1 << self.count()) - 1 } else { 0 },
            "pin" => self.pinned = !self.pinned,
            "pattern-copy" => self.copy_pattern(),
            "pattern-paste" => self.paste_pattern(),
            "pattern-clear" => self.clear_pattern(),
            "pattern-learn" => {
                let (l, to) = (&self.p.shared.learn_note, self.p.shared.marked() + 1);
                l.store(if l.load(Relaxed) == to { 0 } else { to }, Relaxed);
                self.bump();
            }
            "pattern-row" => {
                let shared = &self.p.shared;
                let from = shared.notes[0].load(Relaxed).checked_sub(1).unwrap_or(36).min(112);
                for (n, key) in (0..PATTERNS).zip(from..) {
                    shared.assign(n, Some(key));
                }
                self.touch();
                self.bump();
            }
            "pattern-notes-off" => {
                self.p.shared.notes.iter().for_each(|n| n.store(0, Relaxed));
                self.p.shared.learn_note.store(0, Relaxed);
                self.touch();
                self.bump();
            }

            "capture" => {
                let on = !self.p.shared.capturing.load(Relaxed);
                self.p.shared.set_capturing(on);
                if on {
                    self.say("Recording what plays. Press again to stop.");
                }
            }
            "export-midi" => self.dialog(Purpose::ExportMidi),

            "look-dice" => {
                let mut l = self.p.shared.doc().look;
                let (h, dark) = (self.rng.unit(), self.rng.unit() < 0.75);
                let gap = self.rng.range(0.25, 0.75);
                let mut c = |h: f64, s: (f64, f64), v: (f64, f64)| {
                    let (s, v) = (self.rng.range(s.0, s.1), self.rng.range(v.0, v.1));
                    paint::rgb(to_f32(h.rem_euclid(1.0)), to_f32(s), to_f32(v))
                };
                let new = if dark {
                    Look {
                        back: c(h, (0.15, 0.5), (0.07, 0.16)),
                        main: c(h + 0.45, (0.05, 0.2), (0.85, 0.96)),
                        inner: c(h + gap, (0.5, 0.85), (0.85, 1.0)),
                        outer: c(h + gap + 0.35, (0.4, 0.8), (0.75, 1.0)),
                    }
                } else {
                    Look {
                        back: c(h, (0.02, 0.12), (0.90, 0.97)),
                        main: c(h + 0.45, (0.2, 0.5), (0.10, 0.22)),
                        inner: c(h + gap, (0.65, 0.95), (0.55, 0.85)),
                        outer: c(h + gap + 0.35, (0.5, 0.9), (0.45, 0.75)),
                    }
                };
                for n in 0..4 {
                    if self.look_dice[n] {
                        *part(&mut l, n) = *part(&mut new.clone(), n);
                    }
                }
                self.set_look(l);
            }
            "light" => {
                let now = self.p.shared.doc().look;
                let mut to = now;
                self.settings = settings::edit(|s| to = s.switch(now));
                self.set_look(to);
            }
            "look-keep" => {
                let now = self.p.shared.doc().look;
                let there = LOOKS.iter().map(|l| (l.0, l.1)).chain(self.settings.looks.iter().map(|l| (l.0.as_str(), l.1)));
                if let Some((name, _)) = there.clone().find(|l| l.1 == now) {
                    let why = format!("This look is there already: {name}.");
                    self.say(&why);
                    return;
                }
                let mut name = None;
                self.settings = settings::edit(|s| name = s.keep(now));
                self.show_looks();
                match name {
                    Some(n) => self.say(&format!("Kept as {n}.")),
                    None => self.say("There is no room for more. Right-click one of yours to remove it."),
                }
            }
            "look-reset" => self.set_look(Look::default()),
            "look-default" => {
                let look = self.p.shared.doc().look;
                self.settings = settings::edit(|s| s.look = look);
                self.say("New instances start with this look.");
            }
            "look-export" => self.dialog(Purpose::ExportLook),
            "look-import" => self.dialog(Purpose::ImportLook),

            "show-notes" => self.setting(|s| s.show_notes = !s.show_notes),
            "show-lines" => self.setting(|s| s.show_lines = !s.show_lines),
            "show-orbits" => self.setting(|s| s.show_orbits = !s.show_orbits),
            "show-tips" => self.setting(|s| s.show_tips = !s.show_tips),
            "show-keys" => self.setting(|s| s.show_keys = !s.show_keys),
            "tails" => self.setting(|s| s.tails = !s.tails),
            "presets-folder" => self.dialog(Purpose::PresetFolder),
            "presets-default" => self.setting(|s| s.presets = None),
            "forget-controllers" => {
                for c in &self.p.shared.cc {
                    c.store(0, Relaxed);
                }
                self.touch();
                self.bump();
            }

            "reset-on" => self.reset_bars(id::BAR_ON),
            "reset-channel" => self.reset_bars(id::BAR_CHANNEL),
            "reset-octave" => self.reset_bars(id::BAR_OCTAVE),
            "reset-random" => self.reset_bars(id::BAR_RANDOM),
            "channels-spread" => self.edit(|m| {
                for (b, channel) in (0..BARS).zip(1u8..) {
                    m.set(bar_id(id::BAR_CHANNEL, b), f64::from(channel));
                }
            }),

            "favourites" => {
                self.only_favourites = !self.only_favourites;
                self.filter();
            }
            "favourite" => {
                if let Some(k) = self.chosen.map(|n| self.library[n].key()) {
                    self.favourite(&k);
                }
            }
            "import" => self.dialog(Purpose::ImportPresets),
            "load" => {
                if let Some(n) = self.chosen {
                    self.load_entry(n);
                    self.panel("");
                }
            }
            "duplicate" => self.with_chosen(|m, e| {
                let name = format!("{} copy", e.info.name);
                let path = library::copy_as(e, &name, &m.settings.presets_dir())?;
                Ok(Some(path))
            }),
            "rename" => {
                let name = self.ui.upgrade().map(|ui| ui.global::<Library>().get_name().trim().to_string());
                self.with_chosen(|m, e| {
                    let (Some(name), Source::File(old)) = (name.filter(|n| !n.is_empty()), &e.source) else {
                        return Ok(None);
                    };
                    if name == e.info.name {
                        return Ok(None);
                    }
                    let path = library::copy_as(e, &name, old.parent().unwrap_or(&m.settings.presets_dir()))?;
                    std::fs::remove_file(old)?;
                    Ok(Some(path))
                });
            }
            "delete" => self.with_chosen(|m, e| {
                if let Source::File(p) = &e.source {
                    library::remove(p, &m.settings.presets_dir())?;
                    m.say("Moved to \u{201C}.removed\u{201D} in the preset folder.");
                }
                Ok(None)
            }),
            "export-preset" => {
                if let Some(d) = self.chosen.and_then(|n| self.library[n].data()) {
                    self.dialog(Purpose::ExportPreset(d));
                }
            }

            "file-up" => self.in_dialog(Dialog::up),
            "file-home" => self.in_dialog(|d| d.go(&files::home())),
            "file-ok" => self.file_ok(),
            "file-cancel" => self.close_dialog(),
            _ => self.cmd_n(c, 0),
        }
    }

    fn cmd_n(&mut self, c: &str, n: usize) {
        match c {
            "mode" => {
                let to = Mode::ALL[n.min(Mode::ALL.len() - 1)];
                self.edit(|m| m.p.shared.set_mode(to));
            }
            "style" => self.edit(|m| m.p.shared.set_style(n)),
            "library-mode" => {
                self.only_mode = n.checked_sub(1).and_then(|n| Mode::ALL.get(n)).copied();
                self.filter();
            }
            "bar-toggle" => {
                self.toggle(bar_id(id::BAR_ON, n));
            }
            "bar-select" => {
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                self.with(|ui| ui.global::<View>().set_bar(n as i32));
                self.panel("bars");
            }
            "scale-key" => {
                // The keyboard edits the scale that is showing.
                let mask = self.p.scale_mask() ^ (1 << (n % 12));
                #[allow(clippy::cast_precision_loss)]
                self.edit(|m| {
                    m.p.shared.set_custom_scale(mask);
                    m.set(id::SCALE, SCALE_CUSTOM as f64);
                });
            }
            "pattern" => self.pattern(n.min(PATTERNS - 1)),
            "pattern-mark" => {
                self.p.shared.mark(n);
                self.bump();
            }
            // From one to the other.
            "pattern-drop" => {
                let (from, to) = (n / PATTERNS % PATTERNS, n % PATTERNS);
                if self.p.shared.turn(from).used {
                    let s = bank::get(&self.p, from);
                    self.put_pattern(to, &s);
                    self.say(&format!("{} is now a copy of {}.", bank::letter(to), bank::letter(from)));
                }
            }
            "zoom" => {
                #[allow(clippy::cast_precision_loss)]
                let z = n as f64 / 100.0;
                self.wanted_zoom = Some(z);
                self.resize_end();
            }
            "author" => {
                self.author = n;
                self.filter();
            }
            "preset" => {
                self.chosen = self.shown.get(n).copied();
                self.show_chosen();
            }
            "preset-load" => {
                if let Some(n) = self.shown.get(n).copied() {
                    self.chosen = Some(n);
                    self.load_entry(n);
                    self.show_chosen();
                }
            }
            "preset-favourite" => {
                if let Some(k) = self.shown.get(n).map(|n| self.library[*n].key()) {
                    self.favourite(&k);
                }
            }
            "file" => self.in_dialog(|d| {
                if let Some((p, folder)) = d.rows.get(n).cloned() {
                    if folder {
                        d.go(&p);
                    } else {
                        d.selected = Some(n);
                    }
                }
            }),
            "file-open" => {
                self.cmd_n("file", n);
                if self.dialog.as_ref().is_some_and(|d| d.selected == Some(n) && !d.purpose.naming()) {
                    self.file_ok();
                }
            }
            "colour" => {
                let l = self.p.shared.doc().look;
                self.picker = Some((n.min(3), paint::hsv(*part(&mut l.clone(), n))));
                self.show_picker();
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                self.with(|ui| ui.global::<Picker>().set_open(n as i32));
            }
            "colour-reset" => {
                let mut l = self.p.shared.doc().look;
                *part(&mut l, n) = *part(&mut Look::default(), n);
                self.set_look(l);
            }
            "colour-dice" => {
                self.look_dice[n.min(3)] ^= true;
                self.show_picker();
            }
            "look" => {
                let own = || self.settings.looks.get(n - LOOKS.len()).map(|l| l.1);
                if let Some(l) = LOOKS.get(n).map(|l| l.1).or_else(own) {
                    self.set_look(l);
                }
            }
            "look-remove" => {
                // By name: another window may have changed the list.
                if let Some((name, _)) = n.checked_sub(LOOKS.len()).and_then(|n| self.settings.looks.get(n)).cloned() {
                    self.settings = settings::edit(|s| s.looks.retain(|l| l.0 != name));
                    self.show_looks();
                }
            }
            _ => {
                if !scene::command(self, c, n) {
                    log::warn!("{}: unknown command {c}", product::NAME);
                }
            }
        }
    }

    fn set_text(&mut self, what: &str, text: &str) {
        match what {
            "search" => {
                self.search = text.trim().to_lowercase();
                self.filter();
            }
            "name" => self.check_name(),
            "hex" => {
                if let (Some((n, at)), Some(c)) = (&mut self.picker, state::parse_hex(text)) {
                    *at = paint::hsv(c);
                    let n = *n;
                    let mut l = self.p.shared.doc().look;
                    *part(&mut l, n) = c;
                    self.set_look(l);
                }
            }
            _ => {}
        }
    }

    pub fn panel(&self, name: &str) {
        self.with(|ui| ui.global::<View>().set_panel(name.into()));
    }

    pub fn count(&self) -> usize {
        self.p.count.value_usize().clamp(1, MAX_NOTES)
    }

    fn notes(&mut self, f: impl FnOnce(u128, u128, &mut Rng) -> u128) {
        if let (0, Some(why)) = (self.selected, product::NOTHING_SELECTED) {
            self.say(why);
            return;
        }
        let which = if self.selected == 0 { (1 << self.count()) - 1 } else { self.selected };
        let new = f(self.p.shared.enabled(), which, &mut self.rng);
        self.edit(|m| m.p.shared.set_enabled(new));
    }

    fn reset_bars(&mut self, first: u32) {
        self.edit(|m| {
            for id in (0..BARS).map(|b| bar_id(first, b)) {
                let v = info(id).map_or(0.0, |i| i.default_plain);
                m.set(id, v);
            }
            if first == id::BAR_OCTAVE {
                (0..BARS).for_each(|b| m.p.shared.set_octave_pool(b, crate::shared::DEFAULT_POOL));
            }
        });
    }

    /// Goes to a pattern: when it is time if anything plays, or else now. An empty one
    /// becomes a copy of the one that plays.
    fn pattern(&mut self, n: usize) {
        let shared = Arc::clone(&self.p.shared);
        // Without blocks nobody would make the change.
        let moving = shared.moving.load(Relaxed) && self.blocks.1.elapsed().as_secs_f64() < 0.5;
        let empty = !shared.turn(n).used;
        if empty {
            shared.doc().checkpoint(bank::at(&self.p, n));
        }
        if moving {
            bank::copy_here(&self.p, n);
            // The one that plays takes back what was picked.
            #[allow(clippy::cast_precision_loss)]
            self.set(id::PATTERN, (n + 1) as f64);
        } else {
            bank::go(&self.p, n);
            self.rescan();
        }
        shared.mark(n);
        if empty {
            self.touch();
        }
        self.bump();
    }

    fn put_pattern(&mut self, n: usize, s: &Slot) {
        let before = bank::at(&self.p, n);
        bank::put(&self.p, n, s);
        self.done(before);
        self.rescan();
    }

    fn copy_pattern(&mut self) {
        let n = self.p.shared.marked();
        if !self.p.shared.turn(n).used {
            return self.say("There is nothing in this pattern.");
        }
        let s = bank::get(&self.p, n);
        // A file, so that it can be pasted into another instance.
        let v = serde_json::json!({ product::KEY: 1, "pattern": state::slot_json(&s) });
        let kept = serde_json::to_vec(&v).is_ok_and(|v| write_file(&settings::clipboard(), &v).is_ok());
        self.copied = Some(s).filter(|_| !kept);
        self.say(&format!("Copied {}.", bank::letter(n)));
    }

    fn paste_pattern(&mut self) {
        let file = std::fs::read(settings::clipboard()).ok();
        let file = file.and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok()).map(|v| state::slot_from(&v["pattern"]));
        let Some(s) = self.copied.clone().or(file).filter(|s| s.what.is_some()) else {
            return self.say("Copy a pattern first.");
        };
        let n = self.p.shared.marked();
        self.put_pattern(n, &s);
        self.say(&format!("Pasted into {}.", bank::letter(n)));
    }

    fn clear_pattern(&mut self) {
        let shared = &self.p.shared;
        let n = shared.marked();
        if !shared.turn(n).used {
            return;
        }
        if (0..PATTERNS).filter(|n| shared.turn(*n).used).count() < 2 {
            return self.say("One pattern has to stay.");
        }
        self.put_pattern(n, &Slot::default());
        self.p.shared.mark(n);
        self.say(&format!("{} is empty. Undo brings it back.", bank::letter(n)));
    }

    // ---- looks -------------------------------------------------------------

    fn set_look(&mut self, l: Look) {
        self.p.shared.doc().look = l;
        if let Some((n, at)) = &mut self.picker {
            let c = *part(&mut l.clone(), *n);
            // Greys have no hue of their own; the picker keeps its place.
            if paint::rgb(at.0, at.1, at.2) != c {
                *at = paint::hsv(c);
            }
        }
        self.show_picker();
        self.touch();
    }

    fn pick_colour(&mut self, hue: Option<f32>, sv: Option<(f32, f32)>) {
        let Some((n, at)) = &mut self.picker else { return };
        if let Some(h) = hue {
            at.0 = h.clamp(0.0, 0.9999);
        }
        if let Some((s, v)) = sv {
            (at.1, at.2) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
        }
        let (n, c) = (*n, paint::rgb(at.0, at.1, at.2));
        let mut l = self.p.shared.doc().look;
        *part(&mut l, n) = c;
        self.set_look(l);
    }

    fn show_looks(&self) {
        let now = self.look.unwrap_or_default();
        let own = self.settings.looks.iter().map(|l| (l.0.as_str(), l.1, true));
        let rows: Vec<LookRow> = LOOKS
            .iter()
            .map(|l| (l.0, l.1, false))
            .chain(own)
            .map(|(name, l, own)| LookRow {
                name: name.into(),
                back: colour(l.back),
                main: colour(l.main),
                inner: colour(l.inner),
                outer: colour(l.outer),
                own,
                current: l == now,
            })
            .collect();
        self.with(|ui| ui.global::<Picker>().set_looks(ModelRc::new(VecModel::from(rows))));
    }

    fn show_picker(&self) {
        self.with(|ui| {
            let g = ui.global::<Picker>();
            g.set_dice(ModelRc::new(VecModel::from(self.look_dice.to_vec())));
            if let Some((n, (h, s, v))) = self.picker {
                let c = *part(&mut self.p.shared.doc().look.clone(), n);
                g.set_title(product::COLOURS[n].into());
                g.set_hue(h);
                g.set_saturation(s);
                g.set_value(v);
                g.set_colour(colour(c));
                g.set_hex(format!("#{c:06X}").into());
            }
        });
    }

    // ---- settings ----------------------------------------------------------

    fn setting(&mut self, f: impl FnOnce(&mut Settings)) {
        self.settings = settings::edit(f);
        self.settings_changed();
    }

    fn settings_changed(&mut self) {
        self.with(|ui| {
            let (v, s) = (ui.global::<View>(), &self.settings);
            v.set_show_notes(s.show_notes);
            v.set_show_lines(s.show_lines);
            v.set_show_orbits(s.show_orbits);
            v.set_show_tips(s.show_tips);
            v.set_show_keys(s.show_keys);
            v.set_tails(s.tails);
            v.set_presets_dir(s.presets_dir().to_string_lossy().as_ref().into());
        });
    }

    // ---- presets -----------------------------------------------------------

    fn scan(&mut self) {
        let chosen = self.chosen.map(|n| self.library[n].key());
        self.library = library::scan(&self.settings.presets_dir());
        let mut a: Vec<String> = self.library.iter().map(|e| e.info.author.clone()).filter(|a| !a.is_empty()).collect();
        a.sort_by_key(|a| a.to_lowercase());
        a.dedup();
        let old = self.authors.get(self.author).cloned();
        self.authors = [vec!["Everyone".to_owned()], a].concat();
        self.author = old.and_then(|o| self.authors.iter().position(|a| *a == o)).unwrap_or(0);
        let key = chosen.or_else(|| self.current.clone());
        self.chosen = key.and_then(|k| self.library.iter().position(|e| e.key() == k));
    }

    fn filter(&mut self) {
        let author = (self.author > 0).then(|| &self.authors[self.author]);
        let q = &self.search;
        self.shown = (0..self.library.len())
            .filter(|n| {
                let e = &self.library[*n];
                self.only_mode.is_none_or(|m| e.mode == m)
                    && (!self.only_favourites || self.settings.favourites.contains(&e.key()))
                    && author.is_none_or(|a| e.info.author == *a)
                    && (q.is_empty()
                        || [&e.info.name, &e.info.author, &e.info.description].iter().any(|t| t.to_lowercase().contains(q)))
            })
            .collect();
        let rows: Vec<PresetRow> = self
            .shown
            .iter()
            .map(|n| {
                let e = &self.library[*n];
                PresetRow {
                    name: e.info.name.as_str().into(),
                    author: e.info.author.as_str().into(),
                    favourite: self.settings.favourites.contains(&e.key()),
                    own: matches!(e.source, Source::File(_)),
                }
            })
            .collect();
        let authors: Vec<SharedString> = self.authors.iter().map(|a| a.as_str().into()).collect();
        self.with(|ui| {
            let l = ui.global::<Library>();
            l.set_rows(ModelRc::new(VecModel::from(rows)));
            l.set_authors(ModelRc::new(VecModel::from(authors)));
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            l.set_author(self.author as i32);
            l.set_favourites(self.only_favourites);
            l.set_mode(self.only_mode.map_or(0, |m| m as i32 + 1));
        });
        self.show_chosen();
    }

    fn show_chosen(&self) {
        let e = self.chosen.and_then(|n| self.library.get(n));
        let row = self.chosen.and_then(|n| self.shown.iter().position(|s| *s == n));
        self.with(|ui| {
            let l = ui.global::<Library>();
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            l.set_selected(row.map_or(-1, |r| r as i32));
            let i = e.map(|e| e.info.clone()).unwrap_or_default();
            l.set_name(i.name.into());
            l.set_by(i.author.into());
            l.set_description(i.description.into());
            l.set_own(e.is_some_and(|e| matches!(e.source, Source::File(_))));
            l.set_favourite(e.is_some_and(|e| self.settings.favourites.contains(&e.key())));
        });
    }

    fn favourite(&mut self, key: &str) {
        self.settings = settings::edit(|s| {
            if !s.favourites.remove(key) {
                s.favourites.insert(key.into());
            }
        });
        self.filter();
    }

    fn neighbour(&mut self, forward: bool) {
        self.scan();
        let len = self.library.len();
        if len == 0 {
            return;
        }
        let at = self.current.as_ref().and_then(|k| self.library.iter().position(|e| e.key() == *k));
        self.load_entry(match (at, forward) {
            (Some(n), true) => (n + 1) % len,
            (Some(n), false) => (n + len - 1) % len,
            (None, true) => 0,
            (None, false) => len - 1,
        });
    }

    fn load_entry(&mut self, n: usize) {
        let Some(e) = self.library.get(n) else { return };
        let key = e.key();
        let name = e.info.name.clone();
        let Some(mut preset) = e.load() else {
            self.say("This preset cannot be read.");
            return;
        };
        if preset.info.name.is_empty() {
            preset.info.name = name;
        }
        state::apply_preset(&self.p, preset);
        self.current = Some(key);
        self.selected = 0;
        self.rescan();
    }

    /// Does something to the chosen preset's file, then reads the library
    /// again; with a path, that preset is the chosen one.
    fn with_chosen(&mut self, f: impl FnOnce(&mut Self, &LibEntry) -> std::io::Result<Option<PathBuf>>) {
        let Some(e) = self.chosen.and_then(|n| self.library.get(n)).cloned() else { return };
        match f(self, &e) {
            Ok(path) => {
                self.scan();
                if let Some(p) = path {
                    self.chosen = self.library.iter().position(|e| e.source == Source::File(p.clone()));
                }
                self.filter();
            }
            Err(e) => self.say(&format!("That did not work: {e}")),
        }
    }

    fn new_info(&self) -> PresetInfo {
        self.ui.upgrade().map_or_else(PresetInfo::default, |ui| {
            let l = ui.global::<Library>();
            PresetInfo {
                name: l.get_new_name().trim().into(),
                author: l.get_new_author().trim().into(),
                description: l.get_new_description().trim().into(),
            }
        })
    }

    fn check_name(&self) {
        let name = self.new_info().name;
        let taken = !name.is_empty() && self.settings.presets_dir().join(library::file_name(&name, library::EXT)).exists();
        self.with(|ui| ui.global::<Library>().set_replaces(taken));
    }

    fn save(&mut self) {
        let info = self.new_info();
        if info.name.is_empty() {
            self.say("A preset needs a name.");
            return;
        }
        let path = self.settings.presets_dir().join(library::file_name(&info.name, library::EXT));
        match write_file(&path, &state::write_preset(&self.p, &info)) {
            Ok(()) => {
                self.settings = settings::edit(|s| s.author.clone_from(&info.author));
                self.say(&format!("Saved \u{201C}{}\u{201D}.", info.name));
                self.p.shared.doc().preset = Some(info);
                self.current = Some(path.to_string_lossy().into_owned());
                self.touch();
                self.panel("");
            }
            Err(e) => self.say(&format!("Not saved: {e}")),
        }
    }

    // ---- files -------------------------------------------------------------

    fn dialog(&mut self, purpose: Purpose) {
        let name = match &purpose {
            Purpose::ExportLook => "My look".to_owned(),
            Purpose::ExportPreset(_) => self.chosen.map(|n| self.library[n].info.name.clone()).unwrap_or_default(),
            _ => self.p.shared.doc().preset.as_ref().map_or_else(|| product::NAME.into(), |p| p.name.clone()),
        };
        let dir = if purpose == Purpose::PresetFolder { self.settings.presets_dir() } else { self.last_dir.clone() };
        self.with(|ui| {
            let f = ui.global::<Files>();
            f.set_title(purpose.title().into());
            f.set_action(purpose.action().into());
            f.set_naming(purpose.naming());
            f.set_name(library::file_name(&name, purpose.ext()).into());
        });
        if let Some(ui) = self.ui.upgrade() {
            self.back_to = ui.global::<View>().get_panel().into();
        }
        self.dialog = Some(Dialog::new(purpose, dir));
        self.show_dialog();
        self.panel("files");
    }

    fn in_dialog(&mut self, f: impl FnOnce(&mut Dialog)) {
        if let Some(d) = &mut self.dialog {
            f(d);
        }
        self.show_dialog();
    }

    fn show_dialog(&self) {
        let Some(d) = &self.dialog else { return };
        let rows: Vec<FileRow> =
            d.rows.iter().map(|(p, folder)| FileRow { name: files::name(p).into(), folder: *folder }).collect();
        self.with(|ui| {
            let f = ui.global::<Files>();
            f.set_folder(if d.at_drives() { "Drives".into() } else { d.dir.to_string_lossy().as_ref().into() });
            f.set_rows(ModelRc::new(VecModel::from(rows)));
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            f.set_selected(d.selected.map_or(-1, |n| n as i32));
            if let Some((p, _)) = d.selected.and_then(|n| d.rows.get(n))
                && d.purpose.naming()
            {
                f.set_name(files::name(p).into());
            }
        });
    }

    fn close_dialog(&mut self) {
        self.dialog = None;
        let back = std::mem::take(&mut self.back_to);
        if back == "browser" {
            self.scan();
            self.filter();
        }
        self.panel(&back);
    }

    fn file_ok(&mut self) {
        let Some(d) = &self.dialog else { return };
        let picked = d.selected.and_then(|n| d.rows.get(n)).map(|r| r.0.clone());
        if d.at_drives() {
            self.say("Open a drive first.");
            return;
        }
        let (purpose, dir) = (d.purpose.clone(), d.dir.clone());
        let typed = self.ui.upgrade().map(|ui| ui.global::<Files>().get_name().to_string()).unwrap_or_default();
        let result = match &purpose {
            Purpose::ExportMidi => self.p.shared.midi_file().map(|d| self.export(&dir, &typed, &purpose, &d)),
            Purpose::ExportLook => {
                let l = self.p.shared.doc().look;
                Some(self.export(&dir, &typed, &purpose, &state::write_look(&l)))
            }
            Purpose::ExportPreset(data) => Some(self.export(&dir, &typed, &purpose, data)),
            Purpose::ImportLook => {
                let Some(p) = picked else {
                    self.say("Choose a look file.");
                    return;
                };
                match std::fs::read(&p).ok().and_then(|d| state::read_look(&d)) {
                    Some(l) => {
                        self.set_look(l);
                        Some(Ok("The look is on.".into()))
                    }
                    None => Some(Err(std::io::Error::other("this is not a look"))),
                }
            }
            Purpose::ImportPresets => Some(
                library::import(picked.as_deref().unwrap_or(&dir), &self.settings.presets_dir())
                    .map(|n| if n == 1 { "One preset added.".into() } else { format!("{n} presets added.") }),
            ),
            Purpose::PresetFolder => {
                self.setting(|s| s.presets = Some(dir.clone()));
                Some(Ok("Presets are kept here from now on. Those in the old folder stay there.".into()))
            }
        };
        match result {
            Some(Ok(text)) => {
                self.last_dir = dir;
                self.say(&text);
                self.close_dialog();
            }
            Some(Err(e)) => self.say(&format!("That did not work: {e}")),
            None => self.say("There is no recording yet."),
        }
    }

    fn export(&self, dir: &Path, name: &str, purpose: &Purpose, data: &[u8]) -> std::io::Result<String> {
        let ext = purpose.ext();
        let stem = Path::new(name.trim())
            .extension()
            .filter(|e| e.eq_ignore_ascii_case(ext))
            .map_or(name.trim(), |e| &name.trim()[..name.trim().len() - e.len() - 1]);
        // Never over a file that is there.
        let path = library::free_path(dir, stem, ext);
        write_file(&path, data)?;
        Ok(format!("Written: {}", files::name(&path)))
    }

    fn drag_out(&mut self) {
        let Some(data) = self.p.shared.midi_file() else {
            self.say("There is no recording yet.");
            return;
        };
        let name = self.p.shared.doc().preset.as_ref().map_or_else(|| product::NAME.into(), |p| p.name.clone());
        // The host may read it long after the drop, so each drag has its own.
        let dir = std::env::temp_dir().join(format!("{}-{}", product::KEY, std::process::id()));
        let path = library::free_path(&dir, &name, "mid");
        match write_file(&path, &data) {
            Ok(()) => crate::dnd::start(path),
            Err(e) => self.say(&format!("That did not work: {e}")),
        }
    }

    // ---- the window's size -------------------------------------------------

    fn resize(&mut self, x: f32, y: f32) {
        let (w, h) = crate::window::DESIGN;
        let by = (f64::from(x) / f64::from(w)).max(f64::from(y) / f64::from(h));
        // Applied by the tick: the pointer is faster than any window.
        self.wanted_zoom = Some(self.zoom.get() * by);
    }

    fn resize_now(&mut self) {
        let Some(z) = self.wanted_zoom.take() else { return };
        let old = self.zoom.get();
        self.zoom.set(z);
        let (w, h) = self.zoom.size();
        if self.bridge.as_ref().is_some_and(|b| !b.request_resize(w, h)) {
            self.zoom.set(old);
        }
    }

    fn resize_end(&mut self) {
        self.resize_now();
        let z = self.zoom.get();
        self.settings = settings::edit(|s| s.zoom = z);
    }

    // ---- the keyboard ------------------------------------------------------

    fn keys_up(&mut self) {
        self.p.shared.set_keys(0);
    }

    fn key_at(&mut self, x: f32, y: f32) {
        let (w, h) = self.ui.upgrade().map_or((1.0, 1.0), |ui| (ui.get_piano_width(), ui.get_piano_height()));
        let inside = |k: &PianoKey| x >= k.x && x < k.x + k.w;
        let black = self.black.iter().filter(|_| y < h * 0.62).find(inside);
        let key = black.or_else(|| self.white.iter().find(inside)).map(|k| k.key);
        let held = key.filter(|_| x >= 0.0 && x < w && y >= 0.0 && y < h).map_or(0, |k| 1u128 << k);
        self.p.shared.set_keys(held);
    }

    // ---- the tick ----------------------------------------------------------

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f64().min(0.25);
        self.last = now;
        self.resize_now();
        if self.message_until.is_some_and(|t| now >= t) {
            self.message_until = None;
            self.with(|ui| ui.global::<View>().set_message(SharedString::new()));
        }

        // Automation, the host's undo, controllers.
        let shared = Arc::clone(&self.p.shared);
        let controllers = shared.cc.iter().filter(|c| c.load(Relaxed) != 0).count();
        let mut values: Vec<f64> = infos().iter().map(|i| self.p.get_plain(i.id).unwrap_or(0.0)).collect();
        #[allow(clippy::cast_precision_loss)]
        values.extend([f64::from(shared.learn.load(Relaxed)), controllers as f64]);
        // Of the picture, what rows show: what is selected and how it stands.
        let selected = shared.selected();
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        values.extend([f64::from(shared.layout_serial.load(Relaxed)), selected as u64 as f64, (selected >> 64) as f64]);
        values.push(f64::from(shared.board_serial.load(Relaxed)));
        #[allow(clippy::cast_precision_loss)]
        values.extend([f64::from(shared.sketch_serial.load(Relaxed)), shared.picked_zone().map_or(0.0, |n| n as f64 + 1.0)]);
        #[allow(clippy::cast_precision_loss)]
        values.extend([f64::from(shared.hoops_serial.load(Relaxed)), shared.picked_hoop().map_or(0.0, |n| n as f64 + 1.0)]);
        // And of the patterns.
        #[allow(clippy::cast_precision_loss)]
        {
            values.extend([shared.marked() as f64, shared.learn_note.load(Relaxed) as f64]);
            for n in 0..PATTERNS {
                let t = shared.turn(n);
                values.push(f64::from(t.bars) + f64::from(t.then as u8) / 4.0 + f64::from(shared.notes[n].load(Relaxed)) * 1e3);
            }
        }
        // A string's name comes back from the audio thread.
        values.push(shared.pitch.iter().map(|k| f64::from(k.load(Relaxed))).fold(0.0, |a, k| a * 1.000_1 + k));
        if values != self.values {
            self.values = values;
            self.bump();
        }
        let blocks = shared.blocks.load(Relaxed);
        if blocks != self.blocks.0 {
            self.blocks = (blocks, now);
        }
        if shared.current() != self.pattern {
            // What is in the hand belongs to the pattern that is gone.
            self.pattern = shared.current();
            scene::release(self);
            if let Some(g) = self.grab.take() {
                self.done(g.before);
            }
            self.selected = 0;
            if let Some(b) = &self.bridge {
                b.request_param_rescan();
            }
            self.bump();
        }
        let learned = shared.learned.load(Relaxed);
        if learned != self.learned {
            self.learned = learned;
            self.touch();
            self.bump();
        }
        let loaded = shared.loaded.load(Relaxed);
        if loaded != self.loaded {
            self.loaded = loaded;
            self.selected = 0;
            self.current = None;
            self.bump();
        }

        let Some(ui) = self.ui.upgrade() else { return };
        self.tick_state(&ui, controllers);
        self.tick_scene(&ui, dt);
        self.tick_keys(&ui);
    }

    fn tick_state(&mut self, ui: &AppWindow, controllers: usize) {
        let view = ui.global::<View>();
        let shared = &self.p.shared;
        shared.watched.store(true, Relaxed);
        view.set_mode(shared.mode() as i32);
        let doc = shared.doc();
        view.set_can_undo(!doc.undo.is_empty());
        view.set_can_redo(!doc.redo.is_empty());
        view.set_preset(doc.preset.as_ref().map_or("Untitled", |p| p.name.as_str()).into());
        sync(
            &self.patterns,
            (0..PATTERNS)
                .map(|n| PatternView {
                    letter: bank::letter(n).into(),
                    note: shared.notes[n].load(Relaxed).checked_sub(1).map(note_name).unwrap_or_default().into(),
                    stored: shared.turn(n).used,
                    current: shared.current() == n,
                    marked: shared.marked() == n,
                    wanted: shared.wanted.load(Relaxed) == n + 1,
                })
                .collect(),
        );
        view.set_progress(shared.progress());
        view.set_marked(bank::letter(shared.marked()).into());
        view.set_learning(shared.learn_note.load(Relaxed) == shared.marked() + 1);
        view.set_any_notes(shared.notes.iter().any(|n| n.load(Relaxed) > 0));
        let look = doc.look;
        drop(doc);
        if self.look != Some(look) {
            self.look = Some(look);
            let t = ui.global::<Theme>();
            t.set_back(colour(look.back));
            t.set_main(colour(look.main));
            t.set_inner(colour(look.inner));
            t.set_outer(colour(look.outer));
            t.set_dark(look.dark());
            self.show_looks();
        }
        let mask = self.p.scale_mask();
        sync(&self.scale_keys, (0..12).map(|k| mask & (1 << k) != 0).collect());
        view.set_running(shared.running.load(Relaxed));
        view.set_capturing(shared.capturing.load(Relaxed));
        view.set_has_capture(shared.capture.try_lock().map_or(true, |c| !c.events.is_empty()));
        view.set_pinned(self.pinned);
        view.set_any_selected(self.selected != 0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        {
            view.set_zoom((self.zoom.get() * 100.0).round() as i32);
            view.set_controllers(controllers as i32);
        }
    }

    fn tick_scene(&mut self, ui: &AppWindow, dt: f64) {
        let shared = Arc::clone(&self.p.shared);
        let settings = self.p.settings();
        let count = self.count();
        self.selected &= (1 << count) - 1;

        // Runs on by itself between the audio thread's reports.
        let truth = shared.phase();
        if shared.rate() != 0.0 {
            self.phase += shared.rate() * dt;
            let off = truth - self.phase;
            // Turns, or beats.
            let far = if settings.mode == Mode::Rings { 0.04 } else { 0.2 };
            self.phase += if off.abs() > far { off } else { off * 0.12 };
        } else {
            self.phase = truth;
        }

        let fade = to_f32((-dt * 7.0).exp());
        let glow = |g: &mut f32, seen: &mut u32, now: u32| {
            *g = if now != *seen {
                1.0
            } else if *g < 0.02 {
                0.0
            } else {
                *g * fade
            };
            *seen = now;
        };
        for i in 0..MAX_NOTES {
            glow(&mut self.glow[i], &mut self.fired[i], shared.fired[i].load(Relaxed));
        }
        for b in 0..BARS {
            glow(&mut self.bar_glow[b], &mut self.bar_fired[b], shared.bar_fired[b].load(Relaxed));
        }
        self.scene.draw(
            ui,
            &Frame {
                settings: &settings,
                count,
                phase: self.phase,
                look: self.look.unwrap_or_default(),
                glow: &self.glow,
                bar_glow: &self.bar_glow,
                selected: self.selected,
                show: &self.settings,
                p: &self.p,
                dt,
            },
        );
    }

    fn tick_keys(&mut self, ui: &AppWindow) {
        let width = ui.get_piano_width();
        if !self.settings.show_keys || width <= 0.0 {
            return;
        }
        let look = self.look.unwrap_or_default();
        let shared = &self.p.shared;
        let (sounding, held) = (shared.sounding(), shared.held() | shared.keys());
        let black = |k: u8| matches!(k % 12, 1 | 3 | 6 | 8 | 10);
        #[allow(clippy::cast_precision_loss)]
        let w = width / product::KEYS.filter(|k| !black(*k)).count() as f32;
        let (mut whites, mut blacks) = (Vec::with_capacity(52), Vec::with_capacity(36));
        let mut x = 0.0;
        let light = paint::hsv(look.back).2 > paint::hsv(look.main).2;
        for k in product::KEYS {
            let dark = black(k);
            let bit = 1u128 << k;
            let c = if held & bit != 0 {
                look.main
            } else if sounding & bit != 0 {
                let t = f32::from(k - product::KEYS.start()) / f32::from(product::KEYS.end() - product::KEYS.start());
                paint::mix(look.inner, look.outer, t)
            } else {
                // The black keys are the darker ones, on light looks too.
                let shade = match (light, dark) {
                    (false, false) => 0.17,
                    (false, true) => 0.0,
                    (true, false) => 0.08,
                    (true, true) => 0.75,
                };
                paint::mix(look.back, look.main, shade)
            };
            let key = PianoKey {
                x: if dark { x - w * 0.31 } else { x },
                w: if dark { w * 0.62 } else { w },
                black: dark,
                key: i32::from(k),
                colour: colour(c),
            };
            if dark {
                blacks.push(key);
            } else {
                whites.push(key);
                x += w;
            }
        }
        sync(&self.white, whites);
        sync(&self.black, blacks);
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        self.p.shared.set_keys(0);
        self.p.shared.watched.store(false, Relaxed);
        self.p.shared.learn.store(0, Relaxed);
    }
}

/// A parameter's name as the lists and menus show it.
fn title(i: &ParamInfo) -> &'static str {
    i.name
}

fn part(l: &mut Look, n: usize) -> &mut u32 {
    match n {
        0 => &mut l.back,
        1 => &mut l.main,
        2 => &mut l.inner,
        _ => &mut l.outer,
    }
}
