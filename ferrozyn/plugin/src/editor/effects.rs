//! The effects screens' computations: `ZynEffectGroup`'s placement of the
//! effects by height, the equaliser's response (`VisEq` over the `EQ/coeff`
//! port) and the distortion's curve (`Distortion/waveform`), both computed
//! here from the parameters as MiddleWare would.

use ferrozyn_engine::effects::effect::EffectParams;
use ferrozyn_engine::effects::eq::EQ;
use ferrozyn_engine::globals::{MAX_EQ_BANDS, MAX_FILTER_STAGES};
use ferrozyn_engine::misc::wave_shape_smps::wave_shape_smps;

use super::curves::{Response, data_view, log_grid, magnitude, path_of};
use super::model::Model;

/// `get_units`: the rows an effect type takes (1 for "Disabled", which
/// shows an empty box).
pub fn units(kind: i32) -> i32 {
    match kind {
        4 | 6 | 7 => 2,
        8 => 4,
        _ => 1,
    }
}

/// The effect types of `prefix0/` .. `prefix{max-1}/`.
pub fn types(m: &mut Model, prefix: &str, max: i32) -> Vec<i32> {
    (0..max).map(|i| m.value(&format!("{prefix}{i}/efftype")).map_or(0, |v| v.as_i())).collect()
}

/// `total_len`
pub fn total(types: &[i32]) -> i32 {
    types.iter().map(|&t| units(t)).sum()
}

/// `generate_children`: which effects (kind, slot) or empty boxes (kind -1)
/// fill `nunits` rows from unit `offset` on, with their row and height.
pub fn layout(types: &[i32], nunits: i32, offset: i32) -> Vec<(i32, i32, i32, i32)> {
    let mut locs = Vec::with_capacity(types.len());
    let mut total = 0;
    for &t in types {
        locs.push(total);
        total += units(t);
    }
    let mut out = Vec::new();
    let (mut running, mut excl) = (0, 0);
    for r in 0..nunits {
        let place = r + offset;
        if let Some(elm) = locs.iter().position(|&l| l == place)
            && types[elm] != 0
        {
            let uh = units(types[elm]);
            if r + uh <= nunits {
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                out.push((types[elm], elm as i32, running, uh));
                running += uh;
                excl = uh - 1;
                continue;
            }
        }
        if running < nunits && excl < 1 {
            out.push((-1, -1, running, 1));
            running += 1;
        }
        excl -= 1;
    }
    out
}

/// `VisEq`: the product of every band and stage's biquad (`EQ::getFilter`,
/// `eq_response`) from 1 Hz to 20 kHz on a log scale, as `log10 / 4`.
pub fn eq_response(m: &mut Model, base: &str, w: f32, h: f32) -> Response {
    let grid = log_grid(1.0, 201.0, w, h);
    let mut eq = EQ::new(&EffectParams { insertion: false, Ppreset: 0, srate: 48000, bufsize: 256, filterprotect: false });
    for band in 0..MAX_EQ_BANDS {
        for (bp, name) in ["Ptype", "Pfreq", "Pgain", "Pq", "Pstages"].iter().enumerate() {
            let v = m.value(&format!("{base}EQ/filter{band}/{name}")).map_or(0, |v| v.as_i());
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)]
            eq.set_band(band, bp as i32, v.clamp(0, 127) as u8);
        }
    }
    let len = MAX_EQ_BANDS * MAX_FILTER_STAGES * 3;
    let (mut a, mut b) = (vec![0.0f32; len], vec![0.0f32; len]);
    eq.get_filter(&mut a, &mut b);

    let n = 256;
    let (lo, hi) = (1f32.ln(), 20000f32.ln());
    #[allow(clippy::cast_precision_loss)]
    let xs: Vec<f32> = (0..n).map(|i| (lo + (hi - lo) * i as f32 / (n - 1) as f32).exp()).collect();
    let mut ys = vec![1.0f32; n];
    for f in 0..len / 3 {
        let bb = &b[3 * f..3 * f + 3];
        if bb.iter().map(|x| x.abs()).sum::<f32>() < 1e-6 {
            continue;
        }
        let aa = [0.0, -a[3 * f + 1], -a[3 * f + 2]];
        for (y, x) in ys.iter_mut().zip(&xs) {
            *y *= magnitude(bb, &aa, x / 48000.0 * 2.0, 1);
        }
    }
    data_view(ys.into_iter().map(|y| y.log10() / 4.0), n, w, h, grid)
}

/// `Distortion/waveform`: a ramp through the waveshaper, mixed with the
/// dry ramp by the volume, drawn over -1..1.
pub fn distortion_curve(m: &mut Model, base: &str, w: f32, h: f32) -> String {
    let get = |m: &mut Model, p: &str| m.value(&format!("{base}{p}")).map_or(0, |v| v.as_i()).clamp(0, 127);
    let (vol, ty, drive, off, func) = (
        get(m, "Pvolume"),
        get(m, "Distortion/Ptype"),
        get(m, "Distortion/Pdrive"),
        get(m, "Distortion/Poffset"),
        get(m, "Distortion/Pfuncpar"),
    );
    #[allow(clippy::cast_precision_loss)]
    let orig: Vec<f32> = (0..128).map(|i| 2.0 * (i as f32 / 128.0) - 1.0).collect();
    let mut buf = orig.clone();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    wave_shape_smps(&mut buf, (ty + 1) as u8, drive as u8, off as u8, func as u8);
    #[allow(clippy::cast_precision_loss)]
    let (vol, n) = (vol as f32, buf.len() as f32);
    let pts: Vec<(f32, f32)> = buf
        .iter()
        .zip(&orig)
        .enumerate()
        .map(|(i, (y, o))| {
            let v = (vol * y + (127.0 - vol) * o) / 127.0;
            #[allow(clippy::cast_precision_loss)]
            let x = w * i as f32 / (n - 1.0);
            (x, (h / 2.0 - v * h / 2.0).clamp(0.0, h))
        })
        .collect();
    path_of(&pts)
}
