//! Helpers from `Misc/Util.*`, and Zyn's pseudo-random generator.
//!
//! Zyn keeps one process-wide generator. Here every engine owns its state and
//! installs it on the current thread for the duration of a call
//! ([`with_prng`]), so the sequence of `RND` draws inside one engine is the
//! one the original makes, and two plugin instances never move each other.

use std::cell::Cell;

use crate::globals::VELOCITY_MAX_SCALE;

thread_local! {
    static PRNG_STATE: Cell<u32> = const { Cell::new(0x1234) };
}

/// The generator state of one engine.
#[derive(Clone, Copy, Debug)]
pub struct PrngState(pub u32);

impl Default for PrngState {
    fn default() -> Self {
        PrngState(0x1234)
    }
}

/// Runs `f` with `state` as the thread's generator, then stores the advanced
/// state back. Nested calls are fine: the inner one sees the outer state.
pub fn with_prng<R>(state: &mut PrngState, f: impl FnOnce() -> R) -> R {
    let saved = PRNG_STATE.with(|s| s.replace(state.0));
    let r = f();
    state.0 = PRNG_STATE.with(|s| s.replace(saved));
    r
}

/// `prng()`: the next value, 31 bits.
#[inline]
pub fn prng() -> u32 {
    PRNG_STATE.with(|s| {
        let v = s.get().wrapping_mul(1_103_515_245).wrapping_add(12345);
        s.set(v);
        v & 0x7fff_ffff
    })
}

/// `prng_r(p)`: advances a private state.
#[inline]
pub fn prng_r(p: &mut u32) -> u32 {
    *p = p.wrapping_mul(1_103_515_245).wrapping_add(12345);
    *p
}

/// `sprng(p)`
pub fn sprng(p: u32) {
    PRNG_STATE.with(|s| s.set(p));
}

/// `INT32_MAX_FLOAT`
pub const INT32_MAX_FLOAT: f32 = 2_147_483_520.0; // 0x7fffff80

/// `RND`: 0.0..1.0.
///
/// The reference is built with `-ffast-math`, under which GCC turns the
/// division by `INT32_MAX_FLOAT` into a multiplication by its reciprocal.
/// That form is used here so every random draw matches the reference bit for
/// bit.
#[inline]
pub fn rnd() -> f32 {
    prng() as f32 * (1.0 / INT32_MAX_FLOAT)
}

/// `VelF`: velocity sensing.
pub fn vel_f(velocity: f32, scaling: u8) -> f32 {
    let x = VELOCITY_MAX_SCALE.powf((64.0 - scaling as f32) * (1.0 / 64.0));
    if scaling == 127 || velocity > 0.99 { 1.0 } else { velocity.powf(x) }
}

/// `N_DETUNE_TYPES`
pub const N_DETUNE_TYPES: u8 = 4;

/// `getdetune`: the detune in cents.
pub fn getdetune(dtype: u8, coarsedetune: u16, finedetune: u16) -> f32 {
    let mut octave = (coarsedetune / 1024) as i32;
    if octave >= 8 {
        octave -= 16;
    }
    let octdet = octave as f32 * 1200.0;

    let mut cdetune = (coarsedetune % 1024) as i32;
    if cdetune > 512 {
        cdetune -= 1024;
    }
    let fdetune = finedetune as i32 - 8192;

    let (mut cdet, mut findet);
    match dtype {
        2 => {
            cdet = (cdetune as f32 * 10.0).abs();
            findet = (fdetune as f32 * (1.0 / 8192.0)).abs() * 10.0;
        }
        3 => {
            cdet = (cdetune as f32 * 100.0).abs();
            findet = crate::fastmath::powc(2.3025851_f32, (fdetune as f32 * (1.0 / 8192.0)).abs() * 3.0) * (1.0 / 10.0) - 0.1;
        }
        4 => {
            cdet = (cdetune as f32 * 701.955).abs();
            findet = (crate::fastmath::pow2((fdetune as f32 * (1.0 / 8192.0)).abs() * 12.0) - 1.0) * ((1.0 / 4095.0) * 1200.0);
        }
        _ => {
            cdet = (cdetune as f32 * 50.0).abs();
            findet = (fdetune as f32 * (1.0 / 8192.0)).abs() * 35.0;
        }
    }
    if finedetune < 8192 {
        findet = -findet;
    }
    if cdetune < 0 {
        cdet = -cdet;
    }
    octdet + cdet + findet
}

/// `limit`
#[inline]
pub fn limit<T: PartialOrd>(val: T, min: T, max: T) -> T {
    if val < min {
        min
    } else if val > max {
        max
    } else {
        val
    }
}

/// `interpolate`: linear interpolation.
#[inline]
pub fn interpolate(data: &[f32], pos: f32) -> f32 {
    let l_pos = pos as i32 as usize;
    let r_pos = l_pos + 1;
    let rightness = pos - l_pos as f32;
    data[l_pos] + (data[r_pos] - data[l_pos]) * rightness
}

/// `cinterpolate`: circular linear interpolation.
#[inline]
pub fn cinterpolate(data: &[f32], pos: f32) -> f32 {
    let len = data.len();
    let i_pos = pos as i32 as u32 as usize;
    let l_pos = i_pos % len;
    let r_pos = if l_pos + 1 < len { l_pos + 1 } else { 0 };
    let rightness = pos - i_pos as f32;
    data[l_pos] + (data[r_pos] - data[l_pos]) * rightness
}

/// `invSignal`
pub fn inv_signal(sig: &mut [f32]) {
    for s in sig {
        *s *= -1.0;
    }
}

/// `legalizeFilename`
pub fn legalize_filename(filename: &str) -> String {
    filename
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == ' ' { c } else { '_' })
        .collect()
}

/// libstdc++'s `std::sort` (introsort, then insertion sort), which Zyn's
/// Linux and Windows builds use. It is not stable, and where equal elements
/// end up is part of what Zyn does (two banks of one name). `less` is
/// `operator<`.
pub fn cxx_sort<T: Clone>(v: &mut [T], less: impl Fn(&T, &T) -> bool) {
    let n = v.len();
    if n == 0 {
        return;
    }
    let lg = (usize::BITS - 1 - n.leading_zeros()) as usize;
    introsort_loop(v, 0, n, lg * 2, &less);
    final_insertion_sort(v, 0, n, &less);
}

const S_THRESHOLD: usize = 16;

fn introsort_loop<T: Clone>(v: &mut [T], first: usize, mut last: usize, mut depth: usize, less: &impl Fn(&T, &T) -> bool) {
    while last - first > S_THRESHOLD {
        if depth == 0 {
            make_heap(v, first, last, less);
            sort_heap(v, first, last, less);
            return;
        }
        depth -= 1;
        let cut = unguarded_partition_pivot(v, first, last, less);
        introsort_loop(v, cut, last, depth, less);
        last = cut;
    }
}

fn unguarded_partition_pivot<T: Clone>(v: &mut [T], first: usize, last: usize, less: &impl Fn(&T, &T) -> bool) -> usize {
    let mid = first + (last - first) / 2;
    move_median_to_first(v, first, first + 1, mid, last - 1, less);
    unguarded_partition(v, first + 1, last, first, less)
}

fn move_median_to_first<T>(v: &mut [T], result: usize, a: usize, b: usize, c: usize, less: &impl Fn(&T, &T) -> bool) {
    let other = if less(&v[a], &v[b]) {
        if less(&v[b], &v[c]) {
            b
        } else if less(&v[a], &v[c]) {
            c
        } else {
            a
        }
    } else if less(&v[a], &v[c]) {
        a
    } else if less(&v[b], &v[c]) {
        c
    } else {
        b
    };
    v.swap(result, other);
}

fn unguarded_partition<T>(v: &mut [T], mut first: usize, mut last: usize, pivot: usize, less: &impl Fn(&T, &T) -> bool) -> usize {
    loop {
        while less(&v[first], &v[pivot]) {
            first += 1;
        }
        last -= 1;
        while less(&v[pivot], &v[last]) {
            last -= 1;
        }
        if first >= last {
            return first;
        }
        v.swap(first, last);
        first += 1;
    }
}

fn final_insertion_sort<T: Clone>(v: &mut [T], first: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    if last - first > S_THRESHOLD {
        insertion_sort(v, first, first + S_THRESHOLD, less);
        for i in first + S_THRESHOLD..last {
            unguarded_linear_insert(v, i, less);
        }
    } else {
        insertion_sort(v, first, last, less);
    }
}

fn insertion_sort<T: Clone>(v: &mut [T], first: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    if first == last {
        return;
    }
    for i in first + 1..last {
        if less(&v[i], &v[first]) {
            let val = v[i].clone();
            for j in (first..i).rev() {
                v[j + 1] = v[j].clone();
            }
            v[first] = val;
        } else {
            unguarded_linear_insert(v, i, less);
        }
    }
}

fn unguarded_linear_insert<T: Clone>(v: &mut [T], mut last: usize, less: &impl Fn(&T, &T) -> bool) {
    let val = v[last].clone();
    let mut next = last - 1;
    while less(&val, &v[next]) {
        v[last] = v[next].clone();
        last = next;
        next -= 1;
    }
    v[last] = val;
}

fn make_heap<T: Clone>(v: &mut [T], first: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    let len = last - first;
    if len < 2 {
        return;
    }
    let mut parent = (len - 2) / 2;
    loop {
        let value = v[first + parent].clone();
        adjust_heap(v, first, parent, len, value, less);
        if parent == 0 {
            return;
        }
        parent -= 1;
    }
}

fn sort_heap<T: Clone>(v: &mut [T], first: usize, mut last: usize, less: &impl Fn(&T, &T) -> bool) {
    while last - first > 1 {
        last -= 1;
        // __pop_heap(first, last, last)
        let value = v[last].clone();
        v[last] = v[first].clone();
        adjust_heap(v, first, 0, last - first, value, less);
    }
}

fn adjust_heap<T: Clone>(
    v: &mut [T],
    first: usize,
    mut hole: usize,
    len: usize,
    value: T,
    less: &impl Fn(&T, &T) -> bool,
) {
    let top = hole;
    let mut second = hole;
    while second < (len - 1) / 2 {
        second = 2 * (second + 1);
        if less(&v[first + second], &v[first + second - 1]) {
            second -= 1;
        }
        v[first + hole] = v[first + second].clone();
        hole = second;
    }
    if len & 1 == 0 && second == (len - 2) / 2 {
        second = 2 * (second + 1);
        v[first + hole] = v[first + second - 1].clone();
        hole = second - 1;
    }
    // __push_heap
    let mut parent = hole.wrapping_sub(1) / 2;
    while hole > top && less(&v[first + parent], &value) {
        v[first + hole] = v[first + parent].clone();
        hole = parent;
        parent = hole.wrapping_sub(1) / 2;
    }
    v[first + hole] = value;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prng_matches_zyn() {
        // The first values from prng_state = 0x1234, computed by the C formula.
        let mut st = PrngState::default();
        let v: Vec<u32> = with_prng(&mut st, || (0..3).map(|_| prng()).collect());
        let mut p: u32 = 0x1234;
        let expect: Vec<u32> = (0..3).map(|_| prng_r(&mut p) & 0x7fff_ffff).collect();
        assert_eq!(v, expect);
        assert_eq!(st.0, p);
    }

    #[test]
    fn detune_default_type() {
        assert_eq!(getdetune(1, 0, 8192), 0.0);
        assert_eq!(getdetune(1, 1024, 8192), 1200.0);
    }
}
