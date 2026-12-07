//! The forms the reference build computes some math in.
//!
//! ZynAddSubFX is built with `-O3 -ffast-math`, and GCC then rewrites a
//! number of calls before they ever reach the math library. The port writes
//! them out the same way, so that its results round the way the reference's
//! do. That matters wherever a value feeds an accumulator, a phase above all:
//! a different last bit in a frequency adds up over a note.
//!
//! | C++ source              | what the reference computes |
//! |-------------------------|-----------------------------|
//! | `x / C`                 | `x * (1/C)`, written `x * (1.0 / C)` here |
//! | `powf(2, x)`            | `exp2f(x)`                  |
//! | `powf(C, x)`, C > 0     | `expf(log(C) * x)`          |
//! | `powf(x, n)`, integer n | a chain of multiplications  |
//! | `powf(x, 1.5)`          | `x * sqrtf(x)`              |
//! | `c1 * x / c2`           | `x * (c1 * (1/c2))`: constants in a product are folded |
//!
//! The logarithm of a constant base is folded at compile time and rounded
//! to float; `tools/fastmath.py` writes those constants into the sources.
//! It stays a factor of its own: `powf(10, 1.5 * x / 127)` is
//! `expf(ln10 * (x * (1.5 * (1/127))))`, as the reference's constant pool
//! shows. When in doubt, look up the constant in the reference object
//! (`objcopy --only-section=.rodata.cst4`).

/// `powf(2, x)`
#[inline]
pub fn pow2(x: f32) -> f32 {
    x.exp2()
}

/// `powf(C, x)` for a constant base `C > 0`, given `ln(C)` as a float.
#[inline]
pub fn powc(ln_c: f32, x: f32) -> f32 {
    (ln_c * x).exp()
}

/// `powf(x, n)` for a small integer `n`: GCC's `powi` expansion, which
/// splits `x^n` into `x^(n-k) * x^k` after its own table.
#[inline]
pub fn powi(x: f32, n: u32) -> f32 {
    match n {
        0 => 1.0,
        1 => x,
        2 => x * x,
        3 => x * (x * x),
        4 => {
            let x2 = x * x;
            x2 * x2
        }
        5 => {
            let x2 = x * x;
            x2 * (x * x2)
        }
        6 => {
            let x3 = x * (x * x);
            x3 * x3
        }
        9 => {
            let x3 = x * (x * x);
            x3 * (x3 * x3)
        }
        10 => {
            let x2 = x * x;
            let x5 = x2 * (x * x2);
            x5 * x5
        }
        _ => x.powi(n as i32),
    }
}

/// `powf(x, 1.5)`
#[inline]
pub fn pow1_5(x: f32) -> f32 {
    x * x.sqrt()
}

/// `1.0f / sqrtf(x)`, which GCC emits under `-ffast-math` as `rsqrtss`
/// and one Newton-Raphson step, `((x * r) * r - 3) * (r * -0.5)`. The
/// `rsqrtss` approximation is the CPU's own, so on x86-64 the same
/// instruction is used; elsewhere this is the exact value.
#[inline]
pub fn rsqrt_nr(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
        // SAFETY: SSE is part of the x86-64 baseline.
        let r = unsafe { _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(x))) };
        ((x * r) * r - 3.0) * (r * -0.5)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        1.0 / x.sqrt()
    }
}
