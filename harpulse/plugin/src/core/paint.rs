//! Colour arithmetic on 0xRRGGBB.

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let c = |s: u32| {
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let v = {
            let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32);
            (x + (y - x) * t).round() as u32
        };
        v << s
    };
    c(16) | c(8) | c(0)
}

pub fn hsv(c: u32) -> (f32, f32, f32) {
    #[allow(clippy::cast_precision_loss)]
    let ch = |s: u32| (c >> s & 255) as f32 / 255.0;
    let (r, g, b) = (ch(16), ch(8), ch(0));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max)
}

pub fn rgb(h: f32, s: f32, v: f32) -> u32 {
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let c = ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u32;
        c
    };
    f(5.0) << 16 | f(3.0) << 8 | f(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        for c in [0, 0xFF_FFFF, 0xFF_0000, 0x12_3456, 0xAB_CD01, 0x6C_B4FF] {
            let (h, s, v) = hsv(c);
            assert_eq!(rgb(h, s, v), c, "{c:06x}");
        }
        assert_eq!(mix(0x00_00FF, 0xFF_0001, 0.5), 0x80_0080);
    }
}
