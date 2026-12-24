//! The engine's own transcendental functions (`WORLD_PLAN.md`, phase D).
//!
//! Rust's `sin`, `atan2`, `powf`, `log10` and the like call the platform's maths library, whose
//! last bits differ between machines and builds. Anything the engine stores, saves, or will one day
//! agree on with a server (where a player walks, how fast they grow, where an object is turned to)
//! uses these instead: additions, multiplications, divisions, `floor` and bit manipulation only, so
//! the same inputs give the same bits everywhere. The trigonometry is the SDK's (`plateau_sdk::sin`,
//! `atan2`), so areas and the engine agree. Only `picture` (images for people) may use the library.

pub const PI: f32 = std::f32::consts::PI;
pub const TAU: f32 = std::f32::consts::TAU;
/// A number of its own for each `x` (splitmix64's last steps).
pub fn mix(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

const LN_2: f32 = std::f32::consts::LN_2;
const LOG10_2: f32 = std::f32::consts::LOG10_2;

/// The sine (as `plateau_sdk::sin`): to within about a ten-millionth near nought, a few millionths
/// at forty radians, as its argument's own rounding allows.
#[inline]
pub fn sin(x: f32) -> f32 {
    // Into -pi..pi, then -pi/2..pi/2 by symmetry, then the series to x^11.
    let turns = x * (1.0 / TAU);
    let mut r = (turns - (turns + 0.5).floor()) * TAU;
    if r > PI / 2.0 {
        r = PI - r;
    } else if r < -PI / 2.0 {
        r = -PI - r;
    }
    let r2 = r * r;
    r * (1.0 + r2 * (-1.0 / 6.0 + r2 * (1.0 / 120.0 + r2 * (-1.0 / 5040.0 + r2 * (1.0 / 362_880.0 + r2 * (-1.0 / 39_916_800.0))))))
}

/// The cosine (as `plateau_sdk::cos`).
#[inline]
pub fn cos(x: f32) -> f32 {
    sin(x + PI / 2.0)
}

/// The angle of `(x, y)` from the x axis, from -pi to pi, to within about a hundred-thousandth (as
/// `plateau_sdk::atan2`).
pub fn atan2(y: f32, x: f32) -> f32 {
    let (ax, ay) = (abs(x), abs(y));
    if ax == 0.0 && ay == 0.0 {
        return 0.0;
    }
    let z = if ax < ay { ax / ay } else { ay / ax };
    let z2 = z * z;
    let mut a = z * (0.999_866 + z2 * (-0.330_299_5 + z2 * (0.180_141 + z2 * (-0.085_133 + z2 * 0.020_835_1))));
    if ay > ax {
        a = PI / 2.0 - a;
    }
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 { -a } else { a }
}

/// The base-2 logarithm of a positive, finite, normal `x`, to within a few parts in ten million.
/// Exact for powers of two.
pub fn log2(x: f32) -> f32 {
    if x <= 0.0 || !x.is_finite() {
        return f32::NAN;
    }
    let bits = x.to_bits();
    let mut e = ((bits >> 23) & 0xff) as i32 - 127;
    // The mantissa in [1, 2), then in [sqrt(1/2), sqrt(2)) so the series below converges fast.
    let mut m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    if m > std::f32::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    // ln m = 2 atanh s, s = (m - 1) / (m + 1), |s| < 0.172.
    let s = (m - 1.0) / (m + 1.0);
    let s2 = s * s;
    let ln_m = 2.0 * s * (1.0 + s2 * (1.0 / 3.0 + s2 * (1.0 / 5.0 + s2 * (1.0 / 7.0 + s2 * (1.0 / 9.0)))));
    e as f32 + ln_m * (1.0 / LN_2)
}

/// The base-10 logarithm of a positive, finite, normal `x`.
#[inline]
pub fn log10(x: f32) -> f32 {
    log2(x) * LOG10_2
}

/// Two to the power `y`, to within a few parts in ten million; 0 below `2^-126` and infinity above
/// `2^128`. Exact for whole `y`.
pub fn exp2(y: f32) -> f32 {
    if y.is_nan() {
        return f32::NAN;
    }
    if y >= 128.0 {
        return f32::INFINITY;
    }
    if y < -126.0 {
        return 0.0;
    }
    let k = (y + 0.5).floor();
    let f = (y - k) * LN_2; // |f| <= ln 2 / 2
    let frac = 1.0 + f * (1.0 + f * (1.0 / 2.0 + f * (1.0 / 6.0 + f * (1.0 / 24.0 + f * (1.0 / 120.0 + f * (1.0 / 720.0 + f * (1.0 / 5040.0)))))));
    let k = k as i32;
    if k >= 128 {
        // `frac < 1` here (y just under 128): 2^127 * (2 frac).
        return f32::from_bits(254 << 23) * (2.0 * frac);
    }
    frac * f32::from_bits(((k + 127) as u32) << 23)
}

/// `base` to the power `t`, for a positive, finite, normal `base`. `pow(b, 0) == 1` and
/// `pow(b, 1) == b` exactly.
pub fn pow(base: f32, t: f32) -> f32 {
    if t == 0.0 {
        return 1.0;
    }
    if t == 1.0 {
        return base;
    }
    exp2(t * log2(base))
}

#[inline]
fn abs(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

/// The lesser and the greater of two numbers, the same to the bit on every machine (`WORLD_PLAN.md`,
/// R4). Rust leaves open which of `0.0` and `-0.0` its own `min` and `max` give: x86 gives the second,
/// ARM the one its sign says, and a build without optimizing another again; and a sign is all it takes
/// (`signum`, `atan2`, a save's text). `engine/clippy.toml` refuses those in the engine.
pub trait Exact: Copy {
    /// The lesser: `other` if they are equal, the one that is a number if one is not.
    fn least(self, other: Self) -> Self;
    /// The greater: `other` if they are equal, the one that is a number if one is not.
    fn most(self, other: Self) -> Self;
}

impl Exact for f32 {
    #[inline]
    fn least(self, other: f32) -> f32 {
        if self < other || other.is_nan() { self } else { other }
    }

    #[inline]
    fn most(self, other: f32) -> f32 {
        if self > other || other.is_nan() { self } else { other }
    }
}

impl Exact for f64 {
    #[inline]
    fn least(self, other: f64) -> f64 {
        if self < other || other.is_nan() { self } else { other }
    }

    #[inline]
    fn most(self, other: f64) -> f64 {
        if self > other || other.is_nan() { self } else { other }
    }
}

/// Standard person height in metres (`SIZES[1].1`), used as the reference scale for physics.
pub(crate) const PERSON_HEIGHT: f32 = crate::SIZES[1].1;

#[inline]
pub(crate) fn min_f32(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline]
pub(crate) fn max_f32(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline]
pub(crate) fn abs_f32(x: f32) -> f32 {
    if x < 0.0 { -x } else { x }
}

#[inline]
pub(crate) fn clamp_f32(x: f32, lo: f32, hi: f32) -> f32 {
    min_f32(max_f32(x, lo), hi)
}

#[inline]
pub(crate) fn sub3(u: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    [u[0] - v[0], u[1] - v[1], u[2] - v[2]]
}

#[inline]
pub(crate) fn dot3(u: [f32; 3], v: [f32; 3]) -> f32 {
    u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
}

#[inline]
pub(crate) fn cross3(u: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

#[inline]
pub(crate) fn len3(v: [f32; 3]) -> f32 {
    dot3(v, v).sqrt()
}

#[inline]
pub(crate) fn point_to_aabb_distance(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let dx = max_f32(max_f32(lo[0] - p[0], 0.0), p[0] - hi[0]);
    let dy = max_f32(max_f32(lo[1] - p[1], 0.0), p[1] - hi[1]);
    let dz = max_f32(max_f32(lo[2] - p[2], 0.0), p[2] - hi[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[inline]
pub(crate) fn aabb_to_aabb_distance(alo: [f32; 3], ahi: [f32; 3], blo: [f32; 3], bhi: [f32; 3]) -> f32 {
    let dx = max_f32(max_f32(blo[0] - ahi[0], 0.0), alo[0] - bhi[0]);
    let dy = max_f32(max_f32(blo[1] - ahi[1], 0.0), alo[1] - bhi[1]);
    let dz = max_f32(max_f32(blo[2] - ahi[2], 0.0), alo[2] - bhi[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Checks whether a world AABB `(lo, hi)` can affect chunk `key` (including border collar & AO), as
/// the viewer whose finest level is `viewer` sees it.
#[inline]
pub(crate) fn bounds_affect_chunk(lo: [f32; 3], hi: [f32; 3], key: crate::chunk::Key, viewer: i32) -> bool {
    let o = key.origin();
    let side = key.side();
    let pad = crate::chunk::drawn_within(key, viewer);
    for a in 0..3 {
        if (hi[a] as f64) < o[a] - pad || (lo[a] as f64) > o[a] + side + pad {
            return false;
        }
    }
    true
}

#[inline]
pub(crate) fn smooth_union(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return min_f32(a, b);
    }
    let h = max_f32(k - abs_f32(a - b), 0.0) / k;
    min_f32(a, b) - h * h * k * 0.25
}

#[inline]
pub(crate) fn smooth_cut(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return max_f32(a, -b);
    }
    -smooth_union(-a, b, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Signs of nought and all, whichever machine: Rust's own `max` and `min` leave them open (R4).
    #[test]
    fn the_lesser_and_the_greater_are_the_same_on_every_machine() {
        let (p, n) = (std::hint::black_box(0.0f32), std::hint::black_box(-0.0f32));
        let bits = [p.most(n), n.most(p), p.least(n), n.least(p)].map(f32::to_bits);
        assert_eq!(bits, [n, p, n, p].map(f32::to_bits), "equal, it is the second");
        assert_eq!([(p as f64).most(n as f64), (n as f64).least(p as f64)].map(f64::to_bits), [-0.0f64, 0.0].map(f64::to_bits));
        assert_eq!([f32::NAN.most(1.0), 1.0f32.most(f32::NAN), f32::NAN.least(1.0), 1.0f32.least(f32::NAN)], [1.0; 4], "what is no number is passed over");
        assert_eq!([2.0f32.most(1.0), 1.0f32.most(2.0), 2.0f32.least(1.0), 1.0f32.least(2.0)], [2.0, 2.0, 1.0, 1.0]);
    }

    #[test]
    fn agrees_with_the_library_closely() {
        let mut worst = [0.0f32; 5];
        for i in 0..20_000 {
            let x = -40.0 + i as f32 * 0.004;
            worst[0] = worst[0].max((sin(x) - x.sin()).abs());
            worst[1] = worst[1].max((atan2(x, 3.0 - x * 0.1) - x.atan2(3.0 - x * 0.1)).abs());
            let p = 1e-3 + i as f32 * 0.05;
            worst[2] = worst[2].max(((log2(p) - p.log2()) / p.log2().abs().max(1.0)).abs());
            let y = -30.0 + i as f32 * 0.003;
            worst[3] = worst[3].max(((exp2(y) - y.exp2()) / y.exp2()).abs());
            let b = 0.01 + i as f32 * 0.005;
            let t = (i % 97) as f32 / 96.0;
            worst[4] = worst[4].max(((pow(b, t) - b.powf(t)) / b.powf(t)).abs());
        }
        assert!(worst[0] < 5e-6, "sin {worst:?}");
        assert!(worst[1] < 2e-5, "atan2 {worst:?}");
        assert!(worst[2] < 1e-6, "log2 {worst:?}");
        assert!(worst[3] < 1e-6, "exp2 {worst:?}");
        assert!(worst[4] < 2e-6, "pow {worst:?}");
    }

    #[test]
    fn is_exact_where_it_should_be() {
        for e in -20..20 {
            let x = (e as f32).exp2();
            assert_eq!(log2(x), e as f32);
            assert_eq!(exp2(e as f32), x);
        }
        assert_eq!(pow(0.017, 1.0), 0.017);
        assert_eq!(pow(17.0, 0.0), 1.0);
        assert!((log10(1000.0) - 3.0).abs() < 1e-6);
    }
}
