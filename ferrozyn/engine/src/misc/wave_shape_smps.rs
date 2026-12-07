//! `Misc/WaveShapeSmps`: the waveshaping functions shared by OscilGen's
//! waveshaper and the Distortion effect.
//!
//! The arithmetic follows what the -ffast-math reference build computes
//! (read from its disassembly), not the C++ source: divisions by a
//! loop-invariant are products with its reciprocal, constant terms are
//! folded, sums are regrouped, and the comparisons on `ws` are made on the
//! value before the final `* k + c`. Each such place is marked `fast-math:`.
//!
//! What remains: GCC vectorizes the loops of types 1, 2, 4, 6, 14 and 15
//! four samples at a time and calls glibc's libmvec there
//! (`_ZGVbN4v_atanf`, `_ZGVbN4v_sinf`, `_ZGVbN4v_asinf`, `_ZGVbN4v_expf`,
//! `_ZGVbN4vv_powf`), which can differ from the scalar libm functions used
//! here in the last bit. The remainder of `n % 4` samples (all of them for
//! `n < 4`) goes through scalar libm in the reference too.

// Index loops and if-chains follow the C++ line by line.
#![allow(clippy::needless_range_loop, clippy::manual_clamp)]

/// `1 / x` where the reference's vectorized loop computes it with `rcpps`
/// and one Newton-Raphson step, `(r + r) - (x * r) * r`. The `rcpps`
/// approximation is the CPU's own, so on x86-64 the same instruction is
/// used; elsewhere this is a plain division.
#[inline]
fn rcp_nr(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
        // SAFETY: SSE is part of the x86-64 baseline.
        let r = unsafe { _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(x))) };
        (r + r) - (x * r) * r
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        1.0 / x
    }
}

/// The number of leading samples the reference's vectorized loops handle,
/// four at a time; the rest goes through its scalar loop.
#[inline]
fn vector_len(n: usize) -> usize {
    if n <= 3 { 0 } else { n & !3 }
}

/// `polyblampres`: the four-point polyBLAMP residual (Esqueda, Välimäki,
/// Bilbao 2015, table 1), used to smooth the corners of the limiters.
///
/// fast-math: the closing `res * d_max / 2` is folded into each branch as a
/// factor `h = d_max * 0.5`, the polynomials are regrouped, and `d1 * 2` is
/// `d1 + d1`.
pub fn polyblampres(smp: f32, ws: f32, d_max: f32) -> f32 {
    if d_max == 0.0 {
        return d_max;
    }
    let dist = smp.abs() - ws;
    if dist.abs() >= d_max {
        return 0.0;
    }
    let h = d_max * 0.5;
    if dist < -h {
        let d1 = (dist + d_max) / d_max;
        let d1 = d1 + d1;
        let d2 = d1 * d1;
        ((h * (1.0 / 120.0)) * (d2 * d2)) * d1
    } else if dist < 0.0 {
        let d1 = (dist + h) / d_max;
        let d1 = d1 + d1;
        let d2 = d1 * d1;
        let d3 = d1 * d2;
        let d4 = d1 * d3;
        let a = (d4 * (1.0 / 24.0) + d3 * (1.0 / 12.0)) + (d2 * (1.0 / 12.0) + (1.0 / 120.0));
        let b = (d4 * (-1.0 / 40.0) + (1.0 / 24.0)) * d1;
        (a + b) * h
    } else if dist < h {
        let d1 = dist / d_max;
        let d1 = d1 + d1;
        let d2 = d1 * d1;
        let d4 = d2 * d2;
        let a = d2 * (1.0 / 3.0) - d1 * 0.5;
        let b = (d1 * (1.0 / 40.0)) * d4 + (7.0 / 30.0);
        ((a + b) - d4 * (1.0 / 12.0)) * h
    } else {
        let d1 = (dist - h) / d_max;
        let d1 = d1 + d1;
        let d2 = d1 * d1;
        let d3 = d1 * d2;
        let a = ((d1 * (-1.0 / 120.0) + (1.0 / 24.0)) * d3) * d1;
        let b = d2 * (1.0 / 12.0) - d1 * (1.0 / 24.0);
        (((a - d3 * (1.0 / 12.0)) + b) + (1.0 / 120.0)) * h
    }
}

/// `waveShapeSmps(n, smps, type, drive, offset = 64, funcpar = 0)`: shapes
/// `smps` in place. `smps.len()` is `n`. Type 0 and unknown types leave the
/// samples alone.
pub fn wave_shape_smps(smps: &mut [f32], type_: u8, drive: u8, offset: u8, funcpar: u8) {
    let ws0 = drive as f32 * (1.0 / 127.0);
    let mut par = funcpar as f32 * (1.0 / 127.0);
    let offs = (offset as f32 - 64.0) * (1.0 / 64.0);
    let ws2 = ws0 * ws0;
    let ws3 = ws0 * ws2;
    let ws;
    let tmpv;

    match type_ {
        1 => {
            // Arctangent. fast-math: `- 1 + 0.001` is `- 0.999`, the division
            // by atanf(ws) a product with its reciprocal.
            ws = crate::fastmath::powc(2.3025851_f32, ws2 * 3.0) - 0.999;
            let inv = 1.0 / ws.atan();
            for s in smps.iter_mut() {
                *s = ((*s + offs) * ws).atan() * inv - offs;
            }
        }
        2 => {
            // Asymmetric. fast-math: `0.1 + ws - ws * x` is
            // `(1 - x) * ws + 0.1`; `ws < 1` is tested on ws0^2.
            ws = ws2 * 32.0 + 0.0001;
            tmpv = if ws2 < 0.031_246_875 { ws.sin() + 0.1 } else { 1.1 };
            let inv = 1.0 / tmpv;
            for s in smps.iter_mut() {
                *s = (*s * ((1.0 - *s) * ws + 0.1)).sin() * inv;
            }
        }
        3 => {
            // Pow. fast-math: `(x - x^3) * 3` is `(1 - x*x) * (x * 3)`, and
            // with `/ ws` it is `x * (1 - x*x) * (3 / ws)`.
            ws = ws3 * 20.0 + 0.0001;
            if ws3 < 0.049_994_998 {
                let k = 3.0 / ws;
                for s in smps.iter_mut() {
                    let x = *s * ws;
                    *s = if x.abs() < 1.0 { (x * (1.0 - x * x)) * k } else { 0.0 };
                }
            } else {
                for s in smps.iter_mut() {
                    let x = *s * ws;
                    *s = if x.abs() < 1.0 { (1.0 - x * x) * (x * 3.0) } else { 0.0 };
                }
            }
        }
        4 => {
            // Sine
            ws = ws3 * 32.0 + 0.0001;
            tmpv = if ws3 < 0.049_059_376 { ws.sin() } else { 1.0 };
            let inv = 1.0 / tmpv;
            for s in smps.iter_mut() {
                *s = (*s * ws).sin() * inv;
            }
        }
        5 => {
            // Quantisize. fast-math: the division is a product with the
            // reciprocal, and `floor` is an inline float floor.
            ws = ws2 + 0.000001;
            let inv = 1.0 / ws;
            for s in smps.iter_mut() {
                *s = (*s * inv + 0.5).floor() * ws;
            }
        }
        6 => {
            // Zigzag
            ws = ws3 * 32.0 + 0.0001;
            tmpv = if ws3 < 0.031_246_875 { ws.sin() } else { 1.0 };
            let inv = 1.0 / tmpv;
            for s in smps.iter_mut() {
                *s = (*s * ws).sin().asin() * inv;
            }
        }
        7 => {
            // Limiter
            ws = crate::fastmath::pow2(ws2 * -8.0);
            par *= 0.25;
            // A double comparison and a double result, as in the C++.
            if par as f64 > ws as f64 - 0.01 {
                par = (ws as f64 - 0.01) as f32;
            }
            let inv = 1.0 / ws;
            for s in smps.iter_mut() {
                *s += offs;
                let res = polyblampres(*s, ws, par);
                if *s >= 0.0 {
                    *s = if *s > ws { ws - res } else { *s - res };
                } else {
                    *s = if *s < -ws { res - ws } else { *s + res };
                }
                let res = polyblampres(offs, ws, par);
                if offs >= 0.0 {
                    *s -= if offs >= ws { ws - res } else { offs - res };
                } else if offs <= -ws {
                    // fast-math: `s - (-ws + res)` is `(ws - res) + s`
                    *s += ws - res;
                } else {
                    // fast-math: `s - (offs + res)` is `(s - offs) - res`
                    *s = (*s - offs) - res;
                }
                *s *= inv;
            }
        }
        8 => {
            ws = crate::fastmath::pow2(ws2 * -8.0); // Upper Limiter
            for s in smps.iter_mut() {
                if *s > ws {
                    *s = ws;
                }
                *s *= 2.0;
            }
        }
        9 => {
            ws = crate::fastmath::pow2(ws2 * -8.0); // Lower Limiter
            for s in smps.iter_mut() {
                if *s < -ws {
                    *s = -ws;
                }
                *s *= 2.0;
            }
        }
        10 => {
            // Inverse Limiter
            ws = (crate::fastmath::pow2(ws0 * 6.0) - 1.0) * (1.0 / 64.0);
            if par as f64 > ws as f64 - 0.01 {
                par = (ws as f64 - 0.01) as f32;
            }
            for s in smps.iter_mut() {
                *s += offs;
                let res = polyblampres(*s, ws, par);
                // fast-math: `s - ws + res` is `(res - ws) + s`, and
                // `s + ws - res` is `(ws - res) + s`.
                if *s >= 0.0 {
                    *s = if *s > ws { (res - ws) + *s } else { res };
                } else {
                    *s = if *s < -ws { (ws - res) + *s } else { -res };
                }
                *s -= offs;
            }
        }
        11 => {
            // Clip. fast-math: `ws + 0.5` with `ws = e - 1` is `e - 0.5`, and
            // `(ws + 0.5) * 0.9999` is one loop-invariant factor.
            let k = (crate::fastmath::powc(1.609438_f32, ws2) - 0.5) * 0.9999;
            for s in smps.iter_mut() {
                let a = *s * k;
                *s = a - (a + 0.5).floor();
            }
        }
        12 => {
            // Asym2. fast-math: `tmp * (1 - tmp) * (tmp + 2) / tmpv` is
            // `(tmp * (1/tmpv)) * ((1 - tmp) * (tmp + 2))`.
            ws = ws3 * 30.0 + 0.001;
            tmpv = if ws3 < 0.009_966_668 { ws } else { 1.0 };
            let inv = 1.0 / tmpv;
            for s in smps.iter_mut() {
                let tmp = *s * ws;
                if tmp > -2.0 && tmp < 1.0 {
                    *s = (tmp * inv) * ((1.0 - tmp) * (tmp + 2.0));
                } else {
                    *s = 0.0;
                }
            }
        }
        13 => {
            // Pow2. fast-math: `ws * (1 + ws) / 2` with `ws = c + 0.0001` is
            // `((c + 1.0001) * ws) * 0.5`.
            let c = ws3 * 32.0;
            ws = c + 0.0001;
            tmpv = if ws3 < 0.031_246_875 { ((c + 1.0001) * ws) * 0.5 } else { 1.0 };
            let inv = 1.0 / tmpv;
            for s in smps.iter_mut() {
                let tmp = *s * ws;
                #[allow(clippy::approx_constant)] // Zyn's literal
                let golden = 1.618034;
                if tmp > -1.0 && tmp < golden {
                    *s = (tmp * inv) * (1.0 - tmp);
                } else if tmp > 0.0 {
                    *s = -1.0;
                } else {
                    *s = -2.0;
                }
            }
        }
        14 => {
            // sigmoid. fast-math: `powf(ws, 5)` is `(ws^2)^2 * ws`;
            // `(0.5 - q) / tmpv - (0.5 - qo) / tmpv` is `(qo - q) * (1/tmpv)`;
            // the vectorized loop takes `q = 1 / (e + 1)` from `rcpps` and one
            // Newton-Raphson step, the scalar remainder divides.
            let ws5 = (ws2 * ws2) * ws0;
            ws = ws5 * 80.0 + 0.0001;
            tmpv = if ws5 > 0.124_998_75 { 0.5 } else { 0.5 - 1.0 / (ws.exp() + 1.0) };
            let inv = 1.0 / tmpv;
            let qo = 1.0 / ((offs * ws).min(10.0).max(-10.0).exp() + 1.0);
            let nv = vector_len(smps.len());
            for (i, s) in smps.iter_mut().enumerate() {
                let e = ((*s + offs) * ws).min(10.0).max(-10.0).exp() + 1.0;
                let q = if i < nv { rcp_nr(e) } else { 1.0 / e };
                *s = (qo - q) * inv;
            }
        }
        15 => {
            // tanh soft limiter, x / (1 + |x|^n)^(1/n) (Yeh, Abel, Smith 2007).
            // fast-math: the polynomial in par is in Horner form, and the
            // division by `powf(y, 1/n)` is a product with `powf(y, -1/n)`.
            par = (par * 20.0 + 0.1) * par + 1.0;
            ws = ws2 * 35.0 + 1.0;
            let e = -(1.0 / par);
            let off = offs * (offs.abs().powf(par) + 1.0).powf(e);
            for s in smps.iter_mut() {
                let x = *s * ws + offs;
                *s = x * (x.abs().powf(par) + 1.0).powf(e) - off;
            }
        }
        16 => {
            // cubic distortion, 1.5 * (x - x^3 / 3); the polynomial is double.
            // fast-math: `ws^3 * 20` is `ws^2 * (ws * 20)`.
            ws = ws2 * (ws0 * 20.0) + 0.168;
            for s in smps.iter_mut() {
                *s *= ws;
                *s += offs;
                if s.abs() < 1.0 {
                    *s = (1.5 * (*s as f64 - (*s * *s * *s) as f64 * (1.0 / 3.0))) as f32;
                } else {
                    *s = if *s > 0.0 { 1.0 } else { -1.0 };
                }
                *s = (*s as f64 - 1.5 * (offs as f64 - (offs * offs * offs) as f64 * (1.0 / 3.0))) as f32;
            }
        }
        17 => {
            // square distortion, x * (2 - |x|).
            // fast-math: `ws^3 * 20` is `ws^2 * (ws * 20)`.
            ws = ws2 * (ws0 * 20.0) + 0.168;
            for s in smps.iter_mut() {
                *s *= ws;
                *s += offs;
                if s.abs() < 1.0 {
                    *s *= 2.0 - s.abs();
                } else {
                    *s = if *s > 0.0 { 1.0 } else { -1.0 };
                }
                *s -= offs * (2.0 - offs.abs());
            }
        }
        _ => {}
    }
}
