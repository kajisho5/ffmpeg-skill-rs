//! Numbers, chance, noise, words as distance fields.
use std::ops::*;
pub type F = f32;
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct V { pub x: F, pub y: F, pub z: F }
pub const fn v(x: F, y: F, z: F) -> V { V { x, y, z } }
pub const O: V = v(0., 0., 0.);
pub const ONE: V = v(1., 1., 1.);
pub const UP: V = v(0., 1., 0.);
macro_rules! op { ($($t:ident $f:ident $o:tt)*) => {$(impl $t for V { type Output = V; #[inline(always)] fn $f(self, b: V) -> V { v(self.x $o b.x, self.y $o b.y, self.z $o b.z) } })*} }
op! { Add add + Sub sub - Mul mul * }
impl Mul<F> for V { type Output = V; #[inline(always)] fn mul(self, b: F) -> V { v(self.x * b, self.y * b, self.z * b) } }
impl Neg for V { type Output = V; #[inline(always)] fn neg(self) -> V { v(-self.x, -self.y, -self.z) } }
impl AddAssign for V { #[inline(always)] fn add_assign(&mut self, b: V) { *self = *self + b } }
impl V {
    #[inline(always)] pub fn dot(self, b: V) -> F { self.x * b.x + self.y * b.y + self.z * b.z }
    #[inline(always)] pub fn cross(self, b: V) -> V { v(self.y * b.z - self.z * b.y, self.z * b.x - self.x * b.z, self.x * b.y - self.y * b.x) }
    #[inline(always)] pub fn len(self) -> F { self.dot(self).sqrt() }
    #[inline(always)] pub fn unit(self) -> V { self * (1. / self.len().max(1e-12)) }
    #[inline(always)] pub fn max(self) -> F { self.x.max(self.y).max(self.z) }
    #[inline(always)] pub fn hi(self, b: V) -> V { v(self.x.max(b.x), self.y.max(b.y), self.z.max(b.z)) }
    #[inline(always)] pub fn lo(self, b: V) -> V { v(self.x.min(b.x), self.y.min(b.y), self.z.min(b.z)) }
    #[inline(always)] pub fn exp(self) -> V { v(self.x.exp(), self.y.exp(), self.z.exp()) }
    #[inline(always)] pub fn mix(self, b: V, t: F) -> V { self + (b - self) * t }
    #[inline(always)] pub fn get(self, i: usize) -> F { [self.x, self.y, self.z][i] }
    pub fn side(self) -> (V, V) { let a = if self.y.abs() < 0.9 { UP } else { v(1., 0., 0.) }; let x = a.cross(self).unit(); (x, self.cross(x)) }
}
#[inline(always)] pub fn ease(a: F, b: F, x: F) -> F { let t = ((x - a) / (b - a)).clamp(0., 1.); t * t * (3. - 2. * t) }
#[inline(always)] pub fn mix(a: F, b: F, t: F) -> F { a + (b - a) * t }
/// sRGB hex to linear light
pub fn hex(c: u32) -> V { let f = |s: u32| (((c >> s) & 255) as F / 255.).powf(2.2); v(f(16), f(8), f(0)) }
/// 0 (red) to 1 (violet): what the glass does with white
pub fn spectrum(x: F) -> V {
    let g = |c: F, w: F| (-((x - c) / w).powi(2)).exp();
    v(g(0.02, 0.24) + 0.34 * g(1.0, 0.13), 0.9 * g(0.42, 0.2), 1.05 * g(0.76, 0.17) + 0.1 * g(0.5, 0.1))
}

#[derive(Clone, Copy)]
pub struct Dice(pub u32);
impl Dice {
    #[inline(always)] pub fn new(a: u32, b: u32) -> Self { let mut d = Dice(a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ 0x5bd1_e995); d.next(); d.next(); d }
    #[inline(always)] pub fn next(&mut self) -> u32 { self.0 = self.0.wrapping_mul(747796405).wrapping_add(2891336453); let w = ((self.0 >> ((self.0 >> 28) + 4)) ^ self.0).wrapping_mul(277803737); (w >> 22) ^ w }
    #[inline(always)] pub fn f(&mut self) -> F { (self.next() >> 8) as F * (1. / 16777216.) }
    #[inline(always)] pub fn bell(&mut self) -> (F, F) { let r = (-2. * (1. - self.f()).max(1e-9).ln()).sqrt(); let (s, c) = (self.f() * std::f32::consts::TAU).sin_cos(); (r * c, r * s) }
    pub fn ball(&mut self) -> V { let z = self.f() * 2. - 1.; let (s, c) = (self.f() * std::f32::consts::TAU).sin_cos(); let r = (1. - z * z).max(0.).sqrt(); v(r * c, r * s, z) }
}
#[inline(always)] pub fn hash(x: i32, y: i32, s: u32) -> F { let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ s.wrapping_mul(0xcb1a_b31f); h ^= h >> 13; h = h.wrapping_mul(0x5bd1_e995); h ^= h >> 15; (h & 0xff_ffff) as F / 16777216. }
#[inline(always)] pub fn noise(x: F, y: F) -> F {
    let (i, j) = (x.floor(), y.floor()); let (a, b) = (x - i, y - j); let (u, w) = (a * a * (3. - 2. * a), b * b * (3. - 2. * b)); let (i, j) = (i as i32, j as i32);
    mix(mix(hash(i, j, 7), hash(i + 1, j, 7), u), mix(hash(i, j + 1, 7), hash(i + 1, j + 1, 7), u), w)
}
pub fn fbm(mut x: F, mut y: F, n: usize) -> F { let (mut s, mut a, mut t) = (0., 0.5, 0.); for _ in 0..n { s += a * noise(x, y); t += a; a *= 0.5; (x, y) = (x * 1.62 + y * 1.18 + 3.1, y * 1.62 - x * 1.18 + 7.7); } s / t }

pub struct Word { pub w: usize, pub h: usize, pub u: F, pub x0: F, pub y1: F, pub wide: F, pub from: u32, d: Vec<F> }
impl Word {
    pub fn read(name: &str) -> Word {
        let b = std::fs::read(format!("tex/{name}.sdf")).unwrap_or_else(|_| panic!("no word {name}"));
        let i = |k: usize| u32::from_le_bytes(b[k..k + 4].try_into().unwrap()); let f = |k: usize| F::from_le_bytes(b[k..k + 4].try_into().unwrap());
        let (w, h) = (i(4) as usize, i(8) as usize);
        let d = b[24..].chunks_exact(4).map(|c| F::from_le_bytes(c.try_into().unwrap())).collect();
        Word { w, h, u: f(12), x0: f(16), y1: f(20), wide: w as F * f(12), from: 0, d }
    }
    /// Everywhere inside; or a ball of one em
    pub fn full() -> Word { Word { w: 4, h: 4, u: 1., x0: -2., y1: 2., wide: 4., from: 0, d: vec![-1.; 16] } }
    pub fn disc() -> Word { let n = 200usize; let u = 1.4 / n as F; Word { w: n, h: n, u, x0: -0.7, y1: 0.7, wide: 1.4, from: 0, d: (0..n * n).map(|i| (((i % n) as F + 0.5) * u - 0.7).hypot(((i / n) as F + 0.5) * u - 0.7) - 0.5).collect() } }
    /// Somebody: a head and shoulders
    pub fn person() -> Word { let n = 220usize; let u = 1.32 / n as F; Word { w: n, h: n, u, x0: -0.66, y1: 0.62, wide: 1.32, from: 0, d: (0..n * n).map(|i| { let (x, y) = (((i % n) as F + 0.5) * u - 0.66, 0.62 - ((i / n) as F + 0.5) * u); let head = x.hypot(y - 0.23) - 0.20; let body = (x.hypot(y + 0.56) - 0.47).max(-(y + 0.52)); head.min(body) }).collect() } }
    /// Distance to the outline at (x, y) in em, inside below zero
    #[inline(always)] pub fn at(&self, x: F, y: F) -> F {
        let (a, b) = ((x - self.x0) / self.u - 0.5, (self.y1 - y) / self.u - 0.5);
        let (p, q) = (a.clamp(0., (self.w - 2) as F), b.clamp(0., (self.h - 2) as F)); let (i, j) = (p as usize, q as usize); let (s, t) = ((p - i as F).min(1.), (q - j as F).min(1.)); let k = j * self.w + i;
        let d = mix(mix(self.d[k], self.d[k + 1], s), mix(self.d[k + self.w], self.d[k + self.w + 1], s), t);
        let (ex, ey) = ((a - p).abs() - 1., (b - q).abs() - 1.); if ex > 0. || ey > 0. { d + ex.max(0.).hypot(ey.max(0.)) * self.u } else { d }
    }
    #[inline(always)] pub fn slope(&self, x: F, y: F) -> (F, F) { let e = self.u * 1.5; let (a, b) = (self.at(x + e, y) - self.at(x - e, y), self.at(x, y + e) - self.at(x, y - e)); let l = a.hypot(b).max(1e-9); (a / l, b / l) }
}

/// All words behind each other
pub fn atlas(words: &mut [Word]) -> Vec<F> { let mut o = vec![]; for w in words { w.from = o.len() as u32; o.extend_from_slice(&w.d) } o }
