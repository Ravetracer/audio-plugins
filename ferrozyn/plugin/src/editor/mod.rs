//! The editor: Zyn-Fusion's screens in Slint (`plugin/ui/`).
//!
//! The `.slint` side addresses parameters by Zyn's port paths, through the
//! `Zyn` global's callbacks, which the [`model::Model`] answers. The model
//! lives as long as the window; the host's frame callback drives its tick.

mod browser;
mod curves;
mod effects;
mod files;
mod envelope;
mod model;
mod oscil;
mod pad;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use aura::prelude::*;
use ferrozyn_engine::ports::{Kind, Value};
use slint::{ComponentHandle, Model as _, ModelRc, SharedString, VecModel};

use crate::FerrozynParams;
use ferrozyn_engine::misc::preset_extractor::{preset_copy, preset_paste, Clipboard};
use model::Model;

slint::include_modules!();

/// Zyn-Fusion's window size.
pub const SIZE: (u32, u32) = (1181, 659);

/// `FERROZYN_LOG=1` prints the editor stack's log (window and renderer
/// set-up errors, which otherwise only leave the window empty) to stderr.
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{} {}] {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

pub fn create(params: &Arc<FerrozynParams>) -> Option<Box<dyn Editor>> {
    if std::env::var_os("FERROZYN_LOG").is_some() && log::set_logger(&StderrLog).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    let shared = Arc::clone(&params.shared);
    Some(
        aura_editor::AuraSlintEditor::new(
            SIZE,
            move |_ctx| build(Arc::clone(&shared)),
            |ui: &AppWindow, _ctx| ui.invoke_tick(),
        )
        .into_editor(),
    )
}

/// The value to show before the engine has answered: the port's default.
/// `prefix0` .. `prefix{count-1}` as text lines: strings as they are,
/// integers in decimal, -1 as "x" (an unmapped key).
fn text_lines(m: &mut Model, prefix: &str, count: i32) -> Vec<String> {
    (0..count.max(0))
        .map(|i| match m.value(&format!("{prefix}{i}")) {
            Some(Value::S(s)) => s,
            Some(Value::I(-1)) => "x".into(),
            Some(Value::I(v)) => v.to_string(),
            _ => String::new(),
        })
        .collect()
}

/// `ZynAutomationParam#update_path`: `[min, (min+max)/2, max]` from the
/// bound parameter's metadata as Ruby prints them (integers divide down,
/// floats print with a fraction), top first. Unbound: -1, 0, 1; no range
/// known: nothing.
fn axis_labels(meta: Option<&ferrozyn_engine::ports::Meta>, unbound: bool) -> Vec<String> {
    let (mn, mx, float) = if unbound {
        (-1.0, 1.0, false)
    } else {
        match meta {
            Some(m) => match (m.min, m.max) {
                (Some(a), Some(b)) => (a, b, m.kind == Kind::F),
                _ => return Vec::new(),
            },
            None => return Vec::new(),
        }
    };
    let fmt = |v: f64| {
        if !float {
            #[allow(clippy::cast_possible_truncation)]
            return (v as i64).to_string();
        }
        if v.fract() == 0.0 { format!("{v:.1}") } else { format!("{v}") }
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let mid = if float { (mn + mx) / 2.0 } else { ((mn as i64 + mx as i64).div_euclid(2)) as f64 };
    vec![fmt(mx), fmt(mid), fmt(mn)]
}

fn default_value(m: Option<&ferrozyn_engine::ports::Meta>) -> Option<Value> {
    let m = m?;
    let d = m.default?;
    match m.kind {
        Kind::I => d
            .parse::<i32>()
            .ok()
            .or_else(|| m.option_value(d))
            .map(Value::I),
        Kind::F => d.trim_end_matches('f').parse::<f32>().ok().map(Value::F),
        Kind::T => Some(Value::T(d == "true" || d == "T")),
        Kind::S => Some(Value::S(d.to_owned())),
    }
}

fn build(shared: Arc<crate::Shared>) -> AppWindow {
    let ui = AppWindow::new().expect("the editor's component");
    let model = Rc::new(RefCell::new(Model::new(shared)));
    let z = ui.global::<Zyn>();
    z.set_version(env!("CARGO_PKG_VERSION").into());

    // Reads. The serial argument only makes the binding depend on it.
    let read = {
        let model = Rc::clone(&model);
        move |path: &str| -> (Option<ferrozyn_engine::ports::Meta>, Option<Value>) {
            let mut m = model.borrow_mut();
            let meta = m.meta(path);
            let v = m.value(path).or_else(|| default_value(meta.as_ref()));
            (meta, v)
        }
    };
    {
        let read = read.clone();
        z.on_norm(move |path, _| {
            let (meta, v) = read(&path);
            v.map_or(0.0, |v| model::to_norm(meta.as_ref(), &v))
        });
    }
    {
        let read = read.clone();
        z.on_ival(move |path, _| read(&path).1.map_or(0, |v| v.as_i()));
    }
    {
        let read = read.clone();
        z.on_fval(move |path, _| read(&path).1.map_or(0.0, |v| v.as_f()));
    }
    {
        let read = read.clone();
        z.on_bval(move |path, _| read(&path).1.is_some_and(|v| v.as_t()));
    }
    {
        let read = read.clone();
        z.on_sval(move |path, _| match read(&path).1 {
            Some(Value::S(s)) => SharedString::from(s),
            _ => SharedString::new(),
        });
    }
    {
        let read = read.clone();
        z.on_text(move |path, _| {
            let (meta, v) = read(&path);
            v.map_or_else(SharedString::new, |v| model::display(meta.as_ref(), &v).into())
        });
    }
    {
        // The option's position in the list, for selectors.
        let read = read.clone();
        z.on_index(move |path, _| {
            let (meta, v) = read(&path);
            let Some(v) = v else { return 0 };
            let i = v.as_i();
            let opts = model::options(meta.as_ref());
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            opts.iter().position(|o| o.0 == i).map_or(i, |p| p as i32)
        });
    }

    // Metadata.
    {
        let model = Rc::clone(&model);
        z.on_label(move |path| {
            let meta = model.borrow_mut().meta(&path);
            meta.map_or_else(SharedString::new, |m| m.short.unwrap_or(m.name).into())
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_tip(move |path| {
            let meta = model.borrow_mut().meta(&path);
            meta.map_or_else(SharedString::new, |m| m.doc.into())
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_options(move |path| {
            let meta = model.borrow_mut().meta(&path);
            let names: Vec<SharedString> =
                model::options(meta.as_ref()).iter().map(|o| o.1.into()).collect();
            ModelRc::new(VecModel::from(names))
        });
    }

    // Writes.
    {
        let model = Rc::clone(&model);
        z.on_set_norm(move |path, x| {
            let mut m = model.borrow_mut();
            let meta = m.meta(&path);
            let v = model::from_norm(meta.as_ref(), x);
            m.set(&path, v);
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_set_int(move |path, i| model.borrow_mut().set(&path, Value::I(i)));
    }
    {
        let model = Rc::clone(&model);
        z.on_set_float(move |path, f| model.borrow_mut().set(&path, Value::F(f)));
    }
    {
        let model = Rc::clone(&model);
        z.on_set_bool(move |path, b| model.borrow_mut().set(&path, Value::T(b)));
    }
    {
        let model = Rc::clone(&model);
        z.on_set_str(move |path, s| model.borrow_mut().set(&path, Value::S(s.into())));
    }
    {
        let model = Rc::clone(&model);
        z.on_set_index(move |path, i| {
            let mut m = model.borrow_mut();
            let meta = m.meta(&path);
            let opts = model::options(meta.as_ref());
            #[allow(clippy::cast_sign_loss)]
            let v = opts.get(i as usize).map_or(i, |o| o.0);
            m.set(&path, Value::I(v));
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_reset(move |path| {
            let mut m = model.borrow_mut();
            let meta = m.meta(&path);
            if let Some(v) = default_value(meta.as_ref()) {
                m.set(&path, v);
            }
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_action(move |path| model.borrow_mut().action(&path));
    }
    {
        let model = Rc::clone(&model);
        z.on_note(move |chan, note, vel| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            model.borrow_mut().note(chan.clamp(0, 15) as u8, note.clamp(0, 127) as u8, vel.clamp(0, 127) as u8);
        });
    }

    {
        let model = Rc::clone(&model);
        z.on_controller(move |chan, control, value| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            model.borrow_mut().controller(chan.clamp(0, 15) as u8, control.clamp(0, 127) as u8, value.clamp(0, 127) as u8);
        });
    }
    // The envelope editor. A drag works on a snapshot of the points taken
    // at the press, which the plot shows until the release.
    let drag: Rc<RefCell<Option<envelope::Drag>>> = Rc::new(RefCell::new(None));
    {
        let model = Rc::clone(&model);
        let drag = Rc::clone(&drag);
        z.on_env_view(move |base, w, h, _| {
            let d = drag.borrow();
            let owned;
            let p = match d.as_ref() {
                Some(d) if d.base == base.as_str() => &d.points,
                _ => {
                    owned = envelope::read(&mut model.borrow_mut(), &base);
                    &owned
                }
            };
            let plot = envelope::plot(p, w, h);
            let points: Vec<EnvPoint> = plot.points.iter().map(|&(x, y)| EnvPoint { x, y }).collect();
            EnvView {
                line: plot.line.into(),
                over: plot.over.into(),
                under: plot.under.into(),
                points: ModelRc::new(VecModel::from(points)),
                sustain_x: plot.sustain_x,
                total: p.total().into(),
                free: p.free,
            }
        });
    }
    {
        let model = Rc::clone(&model);
        let drag = Rc::clone(&drag);
        z.on_env_press(move |base, w, h, x, y| {
            let points = envelope::read(&mut model.borrow_mut(), &base);
            let sel = envelope::pick(&points, w, h, x, y);
            #[allow(clippy::cast_sign_loss)]
            let d = envelope::Drag { base: base.into(), sel: sel as usize, points };
            *drag.borrow_mut() = Some(d);
            sel
        });
    }
    {
        let model = Rc::clone(&model);
        let drag = Rc::clone(&drag);
        z.on_env_drag(move |w, h, dx, dy| {
            if let Some(d) = drag.borrow_mut().as_mut() {
                d.moved(&mut model.borrow_mut(), w, h, dx, dy);
            }
        });
    }
    {
        let drag = Rc::clone(&drag);
        let model = Rc::clone(&model);
        z.on_env_release(move || {
            drag.borrow_mut().take();
            model.borrow_mut().dirty = true;
        });
    }

    {
        let model = Rc::clone(&model);
        z.on_lfo_view(move |base, w, h, _| {
            let l = curves::lfo(&mut model.borrow_mut(), &base, w, h);
            let markers: Vec<EnvPoint> = l.markers.iter().map(|&(x, y)| EnvPoint { x, y }).collect();
            LfoView {
                line: l.line.into(),
                over: l.over.into(),
                under: l.under.into(),
                grid: l.grid.into(),
                grid_strong: l.grid_strong.into(),
                markers: ModelRc::new(VecModel::from(markers)),
                split_x: l.split_x,
            }
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_lfo_drag(move |base, delay, dx, dy| curves::lfo_drag(&mut model.borrow_mut(), &base, delay, dx, dy));
    }
    {
        let model = Rc::clone(&model);
        z.on_filter_view(move |base, w, h, _| {
            let r = curves::response(&mut model.borrow_mut(), &base, w, h);
            FilterView { line: r.line.into(), fill: r.fill.into(), grid: r.grid.into() }
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_formant_view(move |base, vowel, w, h, _| {
            let vowel = usize::try_from(vowel).unwrap_or(0).min(ferrozyn_engine::globals::FF_MAX_VOWELS - 1);
            let r = curves::formant_response(&mut model.borrow_mut(), &base, vowel, w, h);
            FilterView { line: r.line.into(), fill: r.fill.into(), grid: r.grid.into() }
        });
    }

    // The editor's copies of the oscillators it plots, by path.
    let mirrors: Rc<RefCell<std::collections::HashMap<String, oscil::Mirror>>> = Rc::default();
    {
        let model = Rc::clone(&model);
        // One copy per oscillator shown (the modulation screen shows two).
        let mirrors = Rc::clone(&mirrors);
        z.on_oscil_plot(move |base, what, w, h, _| {
            let mut m = model.borrow_mut();
            let mut mirrors = mirrors.borrow_mut();
            if mirrors.len() > 24 && !mirrors.contains_key(base.as_str()) {
                mirrors.clear();
            }
            let mirror = mirrors.entry(base.to_string()).or_insert_with(oscil::Mirror::new);
            mirror.plot(&mut m, &base, oscil::What::from_int(what), w, h).into()
        });
    }
    {
        let model2 = Rc::clone(&model);
        let model = Rc::clone(&model);
        let mirrors = Rc::clone(&mirrors);
        let pad = Rc::new(RefCell::new(pad::PadMirror::new()));
        let pad2 = Rc::clone(&pad);
        z.on_pad_harmonics(move |base, w, h, _| {
            let mut m = model.borrow_mut();
            let xs = pad.borrow_mut().nhr(&mut m, &base);
            let osc = format!("{base}oscilgen/");
            let mut mirrors = mirrors.borrow_mut();
            if mirrors.len() > 24 && !mirrors.contains_key(osc.as_str()) {
                mirrors.clear();
            }
            let mirror = mirrors.entry(osc.clone()).or_insert_with(oscil::Mirror::new);
            mirror.plot_spectrum_at(&mut m, &osc, &xs, w, h).into()
        });
        z.on_pad_profile(move |base, w, h, _| {
            let p = pad2.borrow_mut().profile(&mut model2.borrow_mut(), &base, w, h);
            LfoView {
                line: p.line.into(),
                over: p.band.into(),
                under: SharedString::new(),
                grid: p.edges.into(),
                grid_strong: SharedString::new(),
                markers: ModelRc::default(),
                split_x: -1.0,
            }
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_pad_dirty(move |base, _| model.borrow().needs_prepare(&base));
    }

    {
        let model = Rc::clone(&model);
        let pars = RefCell::new(Box::new(ferrozyn_engine::params::sub_note_parameters::SUBnoteParameters::new()));
        z.on_sub_view(move |base, w, h, _| {
            let r = curves::sub_response(&mut model.borrow_mut(), &base, w, h, &mut pars.borrow_mut());
            FilterView { line: r.line.into(), fill: r.fill.into(), grid: r.grid.into() }
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_res_view(move |base, w, h, _| {
            let l = curves::resonance(&mut model.borrow_mut(), &base, w, h);
            LfoView {
                line: l.line.into(),
                over: l.over.into(),
                under: l.under.into(),
                grid: SharedString::new(),
                grid_strong: SharedString::new(),
                markers: ModelRc::default(),
                split_x: -1.0,
            }
        });
    }
    {
        let model = Rc::clone(&model);
        let prev = Rc::new(std::cell::Cell::new(None::<usize>));
        z.on_res_draw(move |base, x, y, press| {
            let last = if press { None } else { prev.get() };
            prev.set(curves::resonance_draw(&mut model.borrow_mut(), &base, x, y, last));
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_axis(move |path| {
            let labels: Vec<SharedString> = axis_labels(model.borrow_mut().meta(&path).as_ref(), path.is_empty())
                .into_iter()
                .map(Into::into)
                .collect();
            ModelRc::new(VecModel::from(labels))
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_lines(move |prefix, count, _| {
            let lines: Vec<SharedString> =
                text_lines(&mut model.borrow_mut(), &prefix, count).into_iter().map(Into::into).collect();
            ModelRc::new(VecModel::from(lines))
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_lines_text(move |prefix, count, _| text_lines(&mut model.borrow_mut(), &prefix, count).join("\n").into());
    }
    {
        let model = Rc::clone(&model);
        let weak = ui.as_weak();
        let clip = Rc::new(RefCell::new(Clipboard::default()));
        {
            let model = Rc::clone(&model);
            let clip = Rc::clone(&clip);
            z.on_copy(move |url, index| {
                let shared = Arc::clone(model.borrow().shared());
                let index = usize::try_from(index).ok();
                shared.with_master(|m| preset_copy(m, &url, index, &mut clip.borrow_mut()));
            });
        }
        {
            let model = Rc::clone(&model);
            z.on_paste(move |url, index| {
                let shared = Arc::clone(model.borrow().shared());
                let index = usize::try_from(index).ok();
                let pasted = shared.with_master(|m| preset_paste(m, &url, index, &clip.borrow())) == Some(true);
                if pasted {
                    let mut m = model.borrow_mut();
                    m.pasted(&url);
                    m.reask();
                }
            });
        }
        z.on_set_microtonal(move |tunings, text| {
            let shared = Arc::clone(model.borrow().shared());
            let err = files::set_microtonal(&shared, tunings, &text);
            model.borrow_mut().reask();
            if let Some(ui) = weak.upgrade() {
                ui.global::<View>().set_warning(err.unwrap_or("").into());
            }
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_detune_text(move |voice, global, _| {
            let mut m = model.borrow_mut();
            let int = |m: &mut Model, p: String, d: i32| m.value(&p).map_or(d, |v| v.as_i());
            let mut dtype = int(&mut m, format!("{voice}PDetuneType"), 0);
            if dtype == 0 {
                dtype = int(&mut m, format!("{global}PDetuneType"), 1);
            }
            let fine = int(&mut m, format!("{voice}PDetune"), 8192);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let cents = ferrozyn_engine::util::getdetune(dtype as u8, 0, fine as u16);
            format!("{} cents", ruby_float(cents)).into()
        });
    }


    // Effects.
    {
        let model = Rc::clone(&model);
        // The same model is handed back while the effect types stay the
        // same: Slint rebuilds a repeater's widgets whenever its model is
        // replaced, which would end a knob drag on every value it sets.
        type Layouts = std::collections::HashMap<SharedString, (Vec<i32>, ModelRc<FxSlot>)>;
        let cache: RefCell<Layouts> = RefCell::default();
        z.on_fx_layout(move |prefix, max, _| {
            let types = effects::types(&mut model.borrow_mut(), &prefix, max);
            let mut cache = cache.borrow_mut();
            if let Some((t, m)) = cache.get(&prefix)
                && *t == types
            {
                return m.clone();
            }
            let slots: Vec<FxSlot> = effects::layout(&types, effects::total(&types), 0)
                .into_iter()
                .map(|(kind, index, y, h)| FxSlot { kind, index, y, h })
                .collect();
            let m = ModelRc::new(VecModel::from(slots));
            cache.insert(prefix, (types, m.clone()));
            m
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_fx_total(move |prefix, max, _| effects::total(&effects::types(&mut model.borrow_mut(), &prefix, max)));
    }
    {
        let model = Rc::clone(&model);
        z.on_eq_view(move |base, w, h, _| {
            let r = effects::eq_response(&mut model.borrow_mut(), &base, w, h);
            FilterView { line: r.line.into(), fill: r.fill.into(), grid: r.grid.into() }
        });
    }
    {
        let model = Rc::clone(&model);
        z.on_dist_curve(move |base, w, h, _| effects::distortion_curve(&mut model.borrow_mut(), &base, w, h).into());
    }
    {
        let model = Rc::clone(&model);
        z.on_watch(move |path| model.borrow_mut().watch(&path));
    }
    {
        let model = Rc::clone(&model);
        z.on_scope(move |path, w, h, _| curves::scope(model.borrow().scope(&path), w, h).into());
    }

    // The instrument browser.
    let browser = Rc::new(RefCell::new(browser::Browser::default()));
    {
        let b = ui.global::<Browser>();
        let strings = |v: &[&str]| -> ModelRc<SharedString> {
            ModelRc::new(VecModel::from(v.iter().map(|s| SharedString::from(*s)).collect::<Vec<_>>()))
        };
        b.set_types(strings(&ferrozyn_engine::misc::bank_db::TYPES));
        b.set_tags(strings(&ferrozyn_engine::misc::bank_db::TAGS));
        // Writes the browser's state back into the global.
        let sync = {
            let weak = ui.as_weak();
            let browser = Rc::clone(&browser);
            Rc::new(move || {
                let Some(ui) = weak.upgrade() else { return };
                let br = browser.borrow();
                let g = ui.global::<Browser>();
                let col = |v: &[(String, String)]| -> ModelRc<SharedString> {
                    ModelRc::new(VecModel::from(v.iter().map(|r| SharedString::from(r.0.as_str())).collect::<Vec<_>>()))
                };
                // A column scrolls back to the top when its rows are
                // replaced, so they are only replaced when they differ.
                let same = |m: &ModelRc<SharedString>, v: &[(String, String)]| {
                    m.row_count() == v.len() && v.iter().enumerate().all(|(i, r)| m.row_data(i).is_some_and(|s| s == r.0.as_str()))
                };
                let idx = |o: Option<usize>| o.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1);
                if !same(&g.get_banks(), &br.banks) {
                    g.set_banks(col(&br.banks));
                }
                if !same(&g.get_rows(), &br.rows) {
                    g.set_rows(col(&br.rows));
                }
                g.set_sel_bank(idx(br.sel_bank));
                g.set_sel_type(idx(br.sel_type));
                g.set_sel_tag(idx(br.sel_tag));
                g.set_sel_row(idx(br.sel_row));
                g.set_write(br.write);
                g.set_scanning(br.scanning());
                g.set_search(br.search.as_str().into());
            })
        };
        let pick = |f: fn(&mut browser::Browser, usize)| {
            let browser = Rc::clone(&browser);
            let sync = Rc::clone(&sync);
            move |i: i32| {
                if let Ok(i) = usize::try_from(i) {
                    f(&mut browser.borrow_mut(), i);
                }
                sync();
            }
        };
        b.on_pick_bank(pick(|br, i| {
            browser::Browser::toggle(&mut br.sel_bank, i);
            br.update();
        }));
        b.on_pick_tag(pick(|br, i| {
            browser::Browser::toggle(&mut br.sel_tag, i);
            br.update();
        }));
        {
            let browser = Rc::clone(&browser);
            let sync = Rc::clone(&sync);
            let model = Rc::clone(&model);
            let weak = ui.as_weak();
            b.on_pick_type(move |i| {
                let Ok(i) = usize::try_from(i) else { return };
                let mut br = browser.borrow_mut();
                browser::Browser::toggle(&mut br.sel_type, i);
                if br.write {
                    // `setType`: the part's instrument type.
                    if let (Some(ui), Some(t)) = (weak.upgrade(), br.sel_type) {
                        let part = ui.global::<View>().get_part();
                        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                        model.borrow_mut().set(&format!("/part{part}/info.Ptype"), Value::I(t as i32));
                    }
                } else {
                    br.update();
                }
                drop(br);
                sync();
            });
        }
        {
            let browser = Rc::clone(&browser);
            let sync = Rc::clone(&sync);
            let model = Rc::clone(&model);
            let weak = ui.as_weak();
            b.on_pick_row(move |i| {
                let Ok(i) = usize::try_from(i) else { return };
                let Some(ui) = weak.upgrade() else { return };
                let part = usize::try_from(ui.global::<View>().get_part()).unwrap_or(0);
                let mut br = browser.borrow_mut();
                browser::Browser::toggle(&mut br.sel_row, i);
                let mut m = model.borrow_mut();
                if br.sel_row.is_some()
                    && let Some(action) = br.load(m.shared(), part)
                {
                    m.action(&action);
                }
                drop((br, m));
                sync();
            });
        }
        {
            let browser = Rc::clone(&browser);
            let sync = Rc::clone(&sync);
            b.on_set_search(move |s| {
                let mut br = browser.borrow_mut();
                br.search = s.to_string();
                br.update();
                drop(br);
                sync();
            });
        }
        {
            let browser = Rc::clone(&browser);
            let sync = Rc::clone(&sync);
            b.on_set_write(move |w| {
                let mut br = browser.borrow_mut();
                br.write = w;
                br.update();
                drop(br);
                sync();
            });
        }
        {
            let browser = Rc::clone(&browser);
            let sync = Rc::clone(&sync);
            let model = Rc::clone(&model);
            let weak = ui.as_weak();
            b.on_execute(move || {
                let Some(ui) = weak.upgrade() else { return };
                let part = usize::try_from(ui.global::<View>().get_part()).unwrap_or(0);
                let shared = Arc::clone(model.borrow().shared());
                let msg = browser.borrow_mut().write_button(&shared, part);
                ui.global::<View>().set_status(msg.into());
                sync();
            });
        }
        {
            let browser = Rc::clone(&browser);
            let sync = Rc::clone(&sync);
            b.on_rescan(move || {
                browser.borrow_mut().rescan();
                sync();
            });
        }
        {
            let browser = Rc::clone(&browser);
            let sync = Rc::clone(&sync);
            b.on_shown(move || {
                browser.borrow_mut().shown();
                sync();
            });
        }
        // Polled by the frame tick.
        let browser = Rc::clone(&browser);
        BROWSER_POLL.with(|p| {
            *p.borrow_mut() = Some(Box::new(move || {
                if browser.borrow_mut().poll() {
                    sync();
                }
            }));
        });
    }

    // The FILE menu and its file selector.
    {
        let files = Rc::new(RefCell::new(files::Files::default()));
        let weak = ui.as_weak();
        // Writes the selector's state into the `Files` global.
        let sync: Rc<dyn Fn()> = {
            let files = Rc::clone(&files);
            let weak = weak.clone();
            Rc::new(move || {
                let Some(ui) = weak.upgrade() else { return };
                let g = ui.global::<Files>();
                let f = files.borrow();
                let strings = |v: &[String]| -> ModelRc<SharedString> {
                    ModelRc::new(VecModel::from(v.iter().map(SharedString::from).collect::<Vec<_>>()))
                };
                // As in the browser: a column scrolls back to the top when
                // its rows are replaced, so only changed rows are.
                let same = |m: &ModelRc<SharedString>, v: &[String]| {
                    m.row_count() == v.len() && v.iter().enumerate().all(|(i, r)| m.row_data(i).is_some_and(|s| s == r.as_str()))
                };
                g.set_favorites(strings(&f.favorites));
                match &f.open {
                    Some(sel) => {
                        g.set_title(sel.title().into());
                        g.set_path(sel.path.as_str().into());
                        if !same(&g.get_dirs(), &sel.dirs) {
                            g.set_dirs(strings(&sel.dirs));
                        }
                        if !same(&g.get_files(), &sel.files) {
                            g.set_files(strings(&sel.files));
                        }
                        g.set_open(true);
                    }
                    None => g.set_open(false),
                }
            })
        };
        // Runs an entry and reports it.
        let finish: Rc<dyn Fn(files::Entry, String)> = {
            let model = Rc::clone(&model);
            let weak = weak.clone();
            Rc::new(move |entry, path| {
                let Some(ui) = weak.upgrade() else { return };
                let view = ui.global::<View>();
                let part = usize::try_from(view.get_part()).unwrap_or(0);
                let gzip = u32::try_from(view.get_cfg_gzip()).unwrap_or(3);
                let shared = Arc::clone(model.borrow().shared());
                let out = files::run(&shared, entry, &path, part, gzip, view.get_cfg_full_xml());
                let mut m = model.borrow_mut();
                if let Some(a) = &out.action {
                    m.action(a);
                }
                m.reask();
                drop(m);
                if out.reset_view {
                    if entry == files::Entry::ClearMaster {
                        view.set_part(0);
                    }
                    view.set_kit(0);
                    view.set_voice(0);
                    view.set_view("add".into());
                    view.set_subview("global".into());
                }
                view.set_status(out.message.into());
            })
        };
        let g = ui.global::<Files>();
        {
            let (files, sync, finish) = (Rc::clone(&files), Rc::clone(&sync), Rc::clone(&finish));
            g.on_menu(move |i| {
                let Some(entry) = files::Entry::from_index(i) else { return };
                if entry.selects() {
                    files.borrow_mut().open(entry);
                    sync();
                } else {
                    finish(entry, String::new());
                }
            });
        }
        {
            let (files, sync) = (Rc::clone(&files), Rc::clone(&sync));
            g.on_pick_dir(move |i| {
                files.borrow_mut().pick_dir(usize::try_from(i).unwrap_or(usize::MAX));
                sync();
            });
        }
        {
            let (files, sync) = (Rc::clone(&files), Rc::clone(&sync));
            g.on_pick_file(move |i| {
                files.borrow_mut().pick_file(usize::try_from(i).unwrap_or(usize::MAX));
                sync();
            });
        }
        {
            let (files, sync) = (Rc::clone(&files), Rc::clone(&sync));
            g.on_edit(move |text| {
                let mut f = files.borrow_mut();
                let before = f.open.as_ref().map(|s| (s.dirs.clone(), s.files.clone()));
                f.edit(&text);
                let after = f.open.as_ref().map(|s| (s.dirs.clone(), s.files.clone()));
                drop(f);
                // Only the lists: rewriting the line would move the cursor.
                if before != after {
                    sync();
                }
            });
        }
        {
            let (files, sync, finish) = (Rc::clone(&files), Rc::clone(&sync), Rc::clone(&finish));
            g.on_enter(move || {
                let done = files.borrow_mut().enter();
                sync();
                if let Some((entry, path)) = done {
                    finish(entry, path);
                }
            });
        }
        {
            let (files, sync) = (Rc::clone(&files), Rc::clone(&sync));
            g.on_cancel(move || {
                files.borrow_mut().open = None;
                sync();
            });
        }
        {
            let (files, sync) = (Rc::clone(&files), Rc::clone(&sync));
            g.on_add_favorite(move || {
                files.borrow_mut().add_favorite();
                sync();
            });
        }
        {
            let (files, sync) = (Rc::clone(&files), Rc::clone(&sync));
            g.on_pick_favorite(move |i| {
                files.borrow_mut().pick_favorite(usize::try_from(i).unwrap_or(usize::MAX));
                sync();
            });
        }
        {
            let (files, sync) = (Rc::clone(&files), Rc::clone(&sync));
            g.on_clear_favorites(move || {
                files.borrow_mut().favorites.clear();
                sync();
            });
        }
    }

    // The frame tick.
    {
        let weak = ui.as_weak();
        let model = Rc::clone(&model);
        let vu = Rc::new(VecModel::from(vec![0.0f32; crate::link::VU_LEN]));
        z.set_vu(ModelRc::from(Rc::clone(&vu)));
        ui.on_tick(move || {
            let Some(ui) = weak.upgrade() else { return };
            let (dirty, peaks, levels) = {
                let mut m = model.borrow_mut();
                m.tick();
                let d = std::mem::take(&mut m.dirty);
                (d, m.peaks(), m.vu())
            };
            BROWSER_POLL.with(|p| {
                if let Some(f) = p.borrow().as_ref() {
                    f();
                }
            });
            for (i, v) in levels.into_iter().enumerate() {
                if vu.row_data(i).is_some_and(|o| o.to_bits() != v.to_bits()) {
                    vu.set_row_data(i, v);
                }
            }
            let z = ui.global::<Zyn>();
            if dirty {
                z.set_serial(z.get_serial().wrapping_add(1));
            }
            ui.set_peak_l(peaks[0]);
            ui.set_peak_r(peaks[1]);
        });
    }
    ui
}

thread_local! {
    /// The browser's poll, run by the frame tick.
    static BROWSER_POLL: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// A float rounded to three places and printed as Ruby's `Float#to_s`
/// does for small values: always with a decimal point.
fn ruby_float(x: f32) -> String {
    let r = (f64::from(x) * 1000.0).round() / 1000.0;
    let s = format!("{r}");
    if s.contains('.') { s } else { format!("{s}.0") }
}
