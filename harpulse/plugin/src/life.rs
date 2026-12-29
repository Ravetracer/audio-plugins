//! The board of the Game of Life: its cells, the playhead, and painting on it. How it
//! lives and what plays is `harpulse_engine::life`; that has rows and columns, this has
//! the window's coordinates.
//!
//! While it plays, what is touched is the generation that is seen, and that becomes the
//! painting. Stopped, the painting is there.

use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;

use aura::prelude::*;
use harpulse_engine::life::{Board, MAX_ROWS, Rules, STAMPS, Show, Way, stamp};
use harpulse_engine::seq::{Length, Settings};
use harpulse_engine::tables::note_name;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::editor::ui::{Curve, Drift, Living, View};
use crate::editor::{AppWindow, Frame, Model, colour, sync, to_f32};
use crate::paint::mix;
use crate::params::{PluginParams, id};
use crate::scene::{line_kinds, string_colour};
use crate::shared::Snapshot;
use crate::state::snapshot;

type P = [f64; 2];

/// How full the board is: a setting of what is painted, no parameter.
pub const DENSITY: u32 = 1100;
/// What a board is filled with that has next to nothing on it.
const USUAL: f64 = 0.28;
/// Room for the names of the rows.
const NAMES: f64 = 44.0;

/// Where the board is in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Field {
    left: f64,
    top: f64,
    wide: f64,
    high: f64,
    rows: usize,
    columns: usize,
}

impl Field {
    fn new(whole: bool, r: &Rules) -> Self {
        // Whole: with nothing else in the window.
        let (left, top, right, bottom) = if whole { (46.0, 62.0, 1234.0, 776.0) } else { (46.0, 98.0, 830.0, 734.0) };
        let left = left + NAMES;
        Self { left, top, wide: right - left, high: bottom - top, rows: r.rows, columns: r.columns }
    }
    #[allow(clippy::cast_precision_loss)]
    fn cell(&self) -> P {
        [self.wide / self.columns as f64, self.high / self.rows as f64]
    }
    /// The upper left corner of a cell.
    #[allow(clippy::cast_precision_loss)]
    fn at(&self, row: usize, column: usize) -> P {
        let [w, h] = self.cell();
        [self.left + column as f64 * w, self.top + (self.rows - 1 - row) as f64 * h]
    }
    /// The cell there, or the nearest.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn nearest(&self, p: P) -> (usize, usize) {
        let [w, h] = self.cell();
        let column = ((p[0] - self.left) / w).max(0.0) as usize;
        let down = ((p[1] - self.top) / h).max(0.0) as usize;
        (self.rows - 1 - down.min(self.rows - 1), column.min(self.columns - 1))
    }
    /// 0 outside, 1 on a cell, 2 on the names.
    fn zone(&self, p: P) -> i32 {
        if !(self.top..self.top + self.high).contains(&p[1]) {
            0
        } else if (self.left..self.left + self.wide).contains(&p[0]) {
            1
        } else {
            2 * i32::from((self.left - NAMES..self.left).contains(&p[0]))
        }
    }
}

enum Hold {
    /// Cells painted, or taken away; the last one, and what there was before.
    Paint { on: bool, last: (usize, usize), before: Snapshot },
    /// Played on the names.
    Play { row: usize },
}

pub struct Scene {
    fills: Rc<VecModel<Curve>>,
    rings: Rc<VecModel<Curve>>,
    names: Rc<VecModel<Drift>>,
    field: Field,
    show: Show,
    hold: Option<Hold>,
    /// 0 is the pen, then the stamps.
    tool: usize,
    turns: u8,
    pointer: Option<P>,
    /// How much of each cell is there: they come and go within a moment.
    level: Vec<f32>,
    /// How old each was when it was last there.
    age: Vec<u8>,
    /// Beats that went by while the board's own time stood still.
    lull: f64,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            fills: Rc::default(),
            rings: Rc::default(),
            names: Rc::default(),
            field: Field::new(false, &Rules::default()),
            show: Show::default(),
            hold: None,
            tool: 0,
            turns: 0,
            pointer: None,
            level: vec![0.0; MAX_ROWS * 32],
            age: vec![0; MAX_ROWS * 32],
            lull: 0.0,
        }
    }
}

/// What is on the board now: the generation that plays, or the painting. What lies
/// outside a board that has been made smaller is still in it.
fn seen(p: &PluginParams) -> Board {
    let (shared, r) = (&p.shared, p.settings().life);
    let painting = shared.board();
    match shared.life.lock() {
        Ok(s) if live(&s, p) => painting.with(&s.cells, r.rows, r.columns),
        _ => painting,
    }
}

/// Whether the audio thread is at the present painting, and has it running.
fn live(s: &Show, p: &PluginParams) -> bool {
    s.running && s.serial == p.shared.board_serial.load(Relaxed)
}

/// What else has to happen before the editor changes a parameter.
pub fn before(p: &PluginParams, id: u32, v: f64) {
    // Held is what is seen, and that has to be in the project.
    if id == id::HOLD && v > 0.5 && !p.hold.value() {
        let now = seen(p);
        if now != p.shared.board() {
            p.shared.set_board(&now);
        }
    }
}

// ---- how full it is ------------------------------------------------------

pub fn info() -> &'static ParamInfo {
    static INFO: OnceLock<ParamInfo> = OnceLock::new();
    INFO.get_or_init(|| ParamInfo {
        id: DENSITY,
        name: "Density",
        short_name: "Density",
        group: "",
        range: ParamRange::Linear { min: 0.0, max: 0.8 },
        default_plain: USUAL,
        flags: ParamFlags::empty(),
        unit: ParamUnit::None,
        kind: ParamValueKind::Float,
        midi_map: None,
        midi_channel: None,
    })
}

#[allow(clippy::cast_precision_loss)]
fn share(b: &Board, r: &Rules) -> f64 {
    b.cut(r.rows, r.columns).count() as f64 / (r.rows * r.columns) as f64
}

pub fn value(p: &PluginParams) -> f64 {
    share(&p.shared.board(), &p.settings().life)
}
pub fn text(p: &PluginParams) -> String {
    let (r, b) = (p.settings().life, p.shared.board());
    let n = b.cut(r.rows, r.columns).count();
    format!("{:.0} %, {n} cell{}", share(&b, &r) * 100.0, if n == 1 { "" } else { "s" })
}
pub fn parse(text: &str) -> Option<f64> {
    let number = text.split('%').next()?.trim().replace(',', ".");
    number.parse::<f64>().ok().map(|v| v / 100.0)
}
/// Cells come or go, always the same ones on the way up and down.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn put(p: &PluginParams, v: f64) {
    let r = p.settings().life;
    let count = (v.clamp(0.0, 1.0) * (r.rows * r.columns) as f64).round() as usize;
    p.shared.set_board(&seen(p).filled(count, 0xCE11, r.rows, r.columns));
}

// ---- the picture ---------------------------------------------------------

/// A cell's box with its corners taken off, `gap` in from each side: left, top, right,
/// bottom.
fn block(d: &mut String, at: P, size: P, gap: [f64; 4]) {
    let (x, y) = (at[0] + gap[0], at[1] + gap[1]);
    let (w, h) = (size[0] - gap[0] - gap[2], size[1] - gap[1] - gap[3]);
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let r = (w.min(h) * 0.22).min(7.0);
    if r < 1.6 {
        let _ = write!(d, "M{x:.1} {y:.1}h{w:.1}v{h:.1}h{:.1}Z", -w);
        return;
    }
    let (a, b) = (w - 2.0 * r, h - 2.0 * r);
    let _ = write!(
        d,
        "M{:.1} {y:.1}h{a:.1}q{r:.1} 0 {r:.1} {r:.1}v{b:.1}q0 {r:.1} {:.1} {r:.1}h{:.1}q{:.1} 0 {:.1} {:.1}v{:.1}q0 {:.1} {r:.1} {:.1}Z",
        x + r,
        -r,
        -a,
        -r,
        -r,
        -r,
        -b,
        -r,
        -r
    );
}

/// Which colour a cell of this age has.
fn shade(age: u8) -> usize {
    match age {
        0 => 0,
        1 => 1,
        2..=3 => 2,
        4..=7 => 3,
        _ => 4,
    }
}

impl Scene {
    pub fn attach(&self, ui: &AppWindow) {
        let g = ui.global::<Living>();
        g.set_fills(ModelRc::from(Rc::clone(&self.fills)));
        g.set_rings(ModelRc::from(Rc::clone(&self.rings)));
        g.set_names(ModelRc::from(Rc::clone(&self.names)));
        let icons: Vec<slint::SharedString> = (0..STAMPS.len()).map(|n| icon(n).into()).collect();
        g.set_icons(ModelRc::new(VecModel::from(icons)));
        let names: Vec<slint::SharedString> = STAMPS.iter().map(|s| s.0.into()).collect();
        g.set_stamps(ModelRc::new(VecModel::from(names)));
    }

    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn draw(&mut self, ui: &AppWindow, f: &Frame) {
        let g = ui.global::<Living>();
        let (shared, look, r) = (&f.p.shared, f.look, f.settings.life);
        let field = Field::new(ui.global::<View>().get_focus_mode(), &r);
        if field != self.field {
            // Another size: nothing comes or goes, it is there.
            self.field = field;
            self.level.fill(0.0);
        }
        if let Ok(s) = shared.life.try_lock() {
            self.show = *s;
        }
        let painting = shared.board();
        let live = live(&self.show, f.p);
        let cells = if live { self.show.cells } else { painting }.cut(r.rows, r.columns);
        let tempo = shared.tempo().max(1.0);
        let beats = f.dt * tempo / 60.0;
        self.lull = if shared.rate() == 0.0 { self.lull + beats } else { 0.0 };

        let size = field.cell();
        let gap = (size[0].min(size[1]) * 0.07).clamp(0.6, 2.5);
        // By age, then those that go.
        let mut fills = [const { String::new() }; 6];
        let (come, go) = (to_f32(1.0 - (-f.dt * 22.0).exp()), to_f32((-f.dt * 11.0).exp()));
        for row in 0..r.rows {
            for column in 0..r.columns {
                let (i, on) = (row * 32 + column, cells.has(row, column));
                let level = &mut self.level[i];
                *level = if on { *level + (1.0 - *level) * come } else { *level * go };
                if *level < 0.03 {
                    continue;
                }
                if on {
                    self.age[i] = if live { self.show.age(row, column) } else { 0 };
                }
                let shy = f64::from(1.0 - *level) * 0.42;
                let mut in_by = [gap + shy * size[0], gap + shy * size[1], gap + shy * size[0], gap + shy * size[1]];
                if on && r.join && r.way == Way::Sweep {
                    if column > 0 && cells.has(row, column - 1) {
                        in_by[0] = -0.5 * gap;
                    }
                    if column + 1 < r.columns && cells.has(row, column + 1) {
                        in_by[2] = -0.5 * gap;
                    }
                }
                block(&mut fills[if on { shade(self.age[i]) } else { 5 }], field.at(row, column), size, in_by);
            }
        }
        let old = |to: f32| colour(mix(mix(look.back, look.main, 0.72), look.back, to));
        let tints = [
            colour(look.inner),
            colour(mix(look.inner, look.main, 0.42)),
            old(0.0),
            old(0.3),
            old(0.52),
            colour(look.main).with_alpha(0.16),
        ];
        let curve = |d: String, c: slint::Color, width: f32| Curve { path: d.into(), colour: c, width };
        let mut fills: Vec<_> = fills.into_iter().zip(tints).map(|(d, c)| curve(d, c, 0.0)).collect();

        let now = f.phase + self.lull;
        let [flashes, rings] = self.plays(f.settings, field, now, tempo, f.show.show_notes);
        let bright = mix(look.outer, if look.dark() { 0xFF_FFFF } else { look.back }, 0.18);
        fills.extend(flashes.into_iter().zip([1.0, 0.66, 0.33]).map(|(d, a)| curve(d, colour(bright).with_alpha(a), 0.0)));
        sync(&self.fills, fills);
        let rings = rings.into_iter().zip([0.7, 0.42, 0.18]);
        sync(&self.rings, rings.map(|(d, a)| curve(d, colour(look.outer).with_alpha(a), 1.8)).collect());

        self.grid(&g, &r, field);
        self.rows(f, field);
        let running = live && shared.rate() != 0.0;
        g.set_running(running);
        g.set_sweeps(running && r.way == Way::Sweep);
        let at = (f.phase / r.step).rem_euclid(r.columns as f64);
        g.set_head(to_f32(field.left + at * size[0]));
        g.set_column(to_f32(field.left + at.floor() * size[0]));
        let number = if live { self.show.number } else { 0 };
        let count = cells.count();
        g.set_status(
            format!("Generation {number}, {count} cell{}{}", if count == 1 { "" } else { "s" }, if r.hold { ", held" } else { "" })
                .into(),
        );
        g.set_empty(count == 0 && painting.empty());
        g.set_tool(self.tool as i32);
        g.set_ghost(self.ghost().into());
    }

    /// What has just played: the cells lit up, and rings around them.
    fn plays(&self, s: &Settings, field: Field, now: f64, tempo: f64, ringed: bool) -> [[String; 3]; 2] {
        let mut d = [const { [const { String::new() }; 3] }; 2];
        let size = field.cell();
        let short = match s.length {
            Length::Seconds(v) => v,
            Length::Loop(part) => part * 4.0 * 60.0 / tempo,
        };
        for p in self.show.played.iter().filter(|p| p.cells != 0 && p.row < field.rows) {
            let age = (now - p.t) * 60.0 / tempo;
            // Lit while it sounds, but not for so long that nothing else shows.
            let lit = p.longer * 60.0 / tempo + short.clamp(0.05, 0.25);
            let past = age - lit;
            if age < 0.0 || past > 0.3 {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let step = |v: f64| (v * 3.0) as usize;
            for column in (0..field.columns).filter(|c| p.cells >> c & 1 == 1) {
                let at = field.at(p.row, column);
                block(&mut d[0][if past <= 0.0 { 0 } else { step(past / 0.3).min(2) }], at, size, [0.0; 4]);
                if ringed && age < 0.4 {
                    let by = -(3.0 + 22.0 * (0.3 + 0.7 * p.loud) * age);
                    block(&mut d[1][step(age / 0.4).min(2)], at, size, [by; 4]);
                }
            }
        }
        d
    }

    #[allow(clippy::cast_precision_loss)]
    fn grid(&self, g: &Living, r: &Rules, field: Field) {
        let [w, h] = field.cell();
        let (mut fine, mut beats) = (String::new(), String::new());
        for c in 0..=field.columns {
            let x = field.left + c as f64 * w;
            // Swept, the beats stand out, and the edges.
            let at = c as f64 * r.step;
            let beat = r.way == Way::Sweep && (at - at.round()).abs() < 1e-6 || c == 0 || c == field.columns;
            let _ = write!(if beat { &mut beats } else { &mut fine }, "M{x:.1} {:.1}v{:.1}", field.top, field.high);
        }
        for i in 0..=field.rows {
            let y = field.top + i as f64 * h;
            let edge = i == 0 || i == field.rows;
            let _ = write!(if edge { &mut beats } else { &mut fine }, "M{:.1} {y:.1}h{:.1}", field.left, field.wide);
        }
        g.set_fine(fine.into());
        g.set_beats(beats.into());
        g.set_left(to_f32(field.left));
        g.set_top(to_f32(field.top));
        g.set_wide(to_f32(field.wide));
        g.set_high(to_f32(field.high));
        g.set_cell(to_f32(w));
    }

    /// The names of the rows, and a band along those of the root.
    fn rows(&self, f: &Frame, field: Field) {
        let keys: Vec<u8> = f.p.shared.pitch[..field.rows].iter().map(|k| k.load(Relaxed)).collect();
        let kinds = line_kinds(f.settings, f.p.shared.lowest.load(Relaxed), &keys);
        let h = field.cell()[1];
        let rows = (0..field.rows).map(|row| {
            let kind = kinds[row];
            let c = if kind == 2 { f.look.main } else { string_colour(&f.look, kind) };
            let shown = f.show.show_lines && (h >= 17.0 || kind == 0 || f.glow[row] > 0.1);
            Drift {
                x: to_f32(field.left),
                y: to_f32(field.at(row, 0)[1] + h / 2.0),
                text: if shown { note_name(keys[row]).into() } else { slint::SharedString::new() },
                colour: colour(c).with_alpha(if kind == 2 { 0.62 + 0.38 * f.glow[row] } else { 1.0 }),
                bold: kind == 0 || f.glow[row] > 0.3,
            }
        });
        sync(&self.names, rows.collect());
    }

    /// What a click would put there.
    fn ghost(&self) -> String {
        let mut d = String::new();
        let field = self.field;
        let Some(p) = self.pointer.filter(|p| field.zone(*p) == 1 && self.hold.is_none()) else { return d };
        let (row, column) = field.nearest(p);
        let cells = if self.tool == 0 { vec![(0, 0)] } else { stamp(self.tool - 1, self.turns) };
        let b = Board::default().stamped(&cells, row, column, field.rows, field.columns);
        for r in 0..field.rows {
            for c in (0..field.columns).filter(|c| b.has(r, *c)) {
                block(&mut d, field.at(r, c), field.cell(), [1.5; 4]);
            }
        }
        d
    }
}

/// A stamp in 24 x 24.
#[allow(clippy::cast_precision_loss)]
fn icon(which: usize) -> String {
    let lines = STAMPS[which].1;
    let (rows, columns) = (lines.len() as f64, lines[0].len() as f64);
    let size = (20.0 / rows.max(columns)).min(5.5);
    let (left, top) = (12.0 - columns * size / 2.0, 12.0 - rows * size / 2.0);
    let gap = (size * 0.08).max(0.1);
    let mut d = String::new();
    for (r, line) in lines.iter().enumerate() {
        for (c, _) in line.chars().enumerate().filter(|c| c.1 == '#') {
            let (x, y) = (left + c as f64 * size + gap, top + r as f64 * size + gap);
            let _ = write!(d, "M{x:.2} {y:.2}h{0:.2}v{0:.2}h-{0:.2}Z", size - 2.0 * gap);
        }
    }
    d
}

/// The cells from one to another, without the first: a fast pointer skips none.
fn between(from: (usize, usize), to: (usize, usize)) -> Vec<(usize, usize)> {
    #[allow(clippy::cast_possible_wrap)]
    let (dr, dc) = (to.0 as isize - from.0 as isize, to.1 as isize - from.1 as isize);
    let n = dr.abs().max(dc.abs());
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = |a: usize, d: isize, k: isize| (a as f64 + d as f64 * k as f64 / n as f64).round() as usize;
    (1..=n).map(|k| (at(from.0, dr, k), at(from.1, dc, k))).collect()
}

/// Whether a painted cell has to be played to be heard.
fn silent(m: &Model) -> bool {
    !m.p.shared.running.load(Relaxed) || m.p.settings().life.way == Way::Births
}

fn paint(m: &Model, cells: &[(usize, usize)], on: bool) {
    let now = seen(&m.p);
    let mut b = now;
    let mut rows = 0;
    for (r, c) in cells {
        if on && !b.has(*r, *c) {
            rows |= 1 << r;
        }
        b.set(*r, *c, on);
    }
    if b != now {
        m.p.shared.set_board(&b);
    }
    if silent(m) {
        m.p.shared.pluck(rows);
    }
}

pub fn press(m: &mut Model, x: f32, y: f32) {
    let p = [f64::from(x), f64::from(y)];
    let field = m.scene.life.field;
    let at = field.nearest(p);
    m.scene.life.pointer = Some(p);
    m.scene.life.hold = match field.zone(p) {
        1 if m.scene.life.tool > 0 => {
            let s = &m.scene.life;
            let cells = stamp(s.tool - 1, s.turns);
            m.edit(|m| m.p.shared.set_board(&seen(&m.p).stamped(&cells, at.0, at.1, field.rows, field.columns)));
            None
        }
        1 => {
            let on = !seen(&m.p).has(at.0, at.1);
            let before = snapshot(&m.p);
            paint(m, &[at], on);
            Some(Hold::Paint { on, last: at, before })
        }
        2 => {
            m.p.shared.pluck(1 << at.0);
            Some(Hold::Play { row: at.0 })
        }
        _ => None,
    };
}

pub fn move_to(m: &mut Model, x: f32, y: f32) {
    let p = [f64::from(x), f64::from(y)];
    let field = m.scene.life.field;
    let at = field.nearest(p);
    m.scene.life.pointer = Some(p);
    let mut cells = None;
    match &mut m.scene.life.hold {
        None => {
            let zone = field.zone(p);
            m.with(|ui| ui.global::<Living>().set_zone(zone));
        }
        Some(Hold::Paint { on, last, .. }) => {
            if *last != at {
                cells = Some((between(*last, at), *on));
                *last = at;
            }
        }
        Some(Hold::Play { row }) => {
            let rows = between((*row, 0), (at.0, 0)).iter().fold(0, |m, r| m | 1 << r.0);
            *row = at.0;
            m.p.shared.pluck(rows);
        }
    }
    if let Some((cells, on)) = cells {
        paint(m, &cells, on);
    }
}

pub fn release(m: &mut Model) {
    if let Some(Hold::Paint { before, .. }) = m.scene.life.hold.take() {
        m.done(before);
    }
}

/// The row there, by hand.
pub fn pluck(m: &Model, x: f32, y: f32) {
    let (field, p) = (m.scene.life.field, [f64::from(x), f64::from(y)]);
    if field.zone(p) != 0 {
        m.p.shared.pluck(1 << field.nearest(p).0);
    }
}

/// Other cells, as many as there are, or as many as usual when there are hardly any.
pub fn dice(m: &mut Model) {
    let r = m.p.settings().life;
    let was = share(&seen(&m.p), &r);
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = (if was < 0.12 { USUAL } else { was } * (r.rows * r.columns) as f64) as usize;
    let seed = m.rng.below(usize::MAX) as u64;
    let empty = m.p.shared.board().with(&Board::default(), r.rows, r.columns);
    m.p.shared.set_board(&empty.filled(count, seed, r.rows, r.columns));
}

pub fn command(m: &mut Model, c: &str, n: usize) -> bool {
    let r = m.p.settings().life;
    match c {
        "life-tool" => {
            // A stamp clicked again is the pen.
            let s = &mut m.scene.life;
            s.tool = if n == s.tool || n > STAMPS.len() { 0 } else { n };
        }
        "life-turn" => m.scene.life.turns = (m.scene.life.turns + if n == 0 { 1 } else { 3 }) % 4,
        "life-random" => m.edit(dice),
        "life-clear" => m.edit(|m| {
            let b = m.p.shared.board().with(&Board::default(), r.rows, r.columns);
            m.p.shared.set_board(&b);
        }),
        "life-keep" => {
            let shared = std::sync::Arc::clone(&m.p.shared);
            let last = shared.life.lock().map_or(Board::default(), |s| if live(&s, &m.p) { s.cells } else { s.last });
            if last.empty() {
                m.say("Nothing has played yet");
            } else {
                m.edit(|m| shared.set_board(&m.p.shared.board().with(&last, r.rows, r.columns)));
            }
        }
        "life-nudge" => {
            let (up, right) = [(0, -1), (0, 1), (1, 0), (-1, 0)][n % 4];
            m.edit(|m| m.p.shared.set_board(&seen(&m.p).moved(up, right, r.rows, r.columns)));
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_where_it_is_drawn() {
        for whole in [false, true] {
            for (rows, columns) in [(8, 8), (16, 16), (32, 32), (9, 31)] {
                let f = Field::new(whole, &Rules { rows, columns, ..Rules::default() });
                for row in 0..rows {
                    for column in 0..columns {
                        let (at, size) = (f.at(row, column), f.cell());
                        for part in [0.02, 0.5, 0.98] {
                            let p = [at[0] + size[0] * part, at[1] + size[1] * part];
                            assert_eq!((f.nearest(p), f.zone(p)), ((row, column), 1));
                        }
                    }
                }
                // The lowest note is at the bottom.
                assert!(f.at(0, 0)[1] > f.at(rows - 1, 0)[1]);
                let mid = f.top + 5.0;
                assert_eq!((f.zone([f.left - 9.0, mid]), f.zone([f.left - 99.0, mid]), f.zone([f.left, f.top - 1.0])), (2, 0, 0));
                assert_eq!(f.nearest([0.0, 0.0]), (rows - 1, 0));
            }
        }
    }

    #[test]
    fn a_fast_pointer_skips_no_cell() {
        assert!(between((3, 3), (3, 3)).is_empty());
        assert_eq!(between((3, 3), (3, 6)), [(3, 4), (3, 5), (3, 6)]);
        assert_eq!(between((5, 1), (1, 3)), [(4, 2), (3, 2), (2, 3), (1, 3)]);
    }

    #[test]
    fn density_adds_and_takes_away() {
        let p = PluginParams::default();
        for v in [0.1, 0.5, 0.25, 0.0, 0.8] {
            put(&p, v);
            assert!((value(&p) - v).abs() < 0.003, "{v}: {}", text(&p));
            assert!((parse(&text(&p)).unwrap() - v).abs() < 0.006);
        }
        assert_eq!((parse("30"), parse("30 %"), parse("x")), (Some(0.3), Some(0.3), None));
    }

    #[test]
    fn hold_keeps_what_is_seen() {
        let p = PluginParams::default();
        let first = p.shared.board();
        let other = first.moved(1, 1, 16, 16);
        {
            let mut s = p.shared.life.lock().unwrap();
            (s.cells, s.running, s.serial) = (other, true, p.shared.board_serial.load(Relaxed));
        }
        before(&p, id::ROWS, 1.0);
        assert_eq!(p.shared.board(), first);
        before(&p, id::HOLD, 1.0);
        assert_eq!(p.shared.board(), other);
        // What the audio thread shows is of an older painting now.
        p.shared.set_board(&first);
        assert_eq!(seen(&p), first);
    }
}
