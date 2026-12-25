//! Where it happens: a wet quay at night, the sea, the lights of the far shore, fog. All of it formulas.
use crate::{base::*, glass::*};
#[derive(Clone, Copy)]
pub struct Lamp { pub p: V, pub c: V }
pub struct Quay { pub lamps: Vec<Lamp>, pub glow: Vec<Lamp>, /** 0 dry, 1 flooded */ pub wet: F, /** rings of a hit: place, age in seconds, height */ pub ring: (V, F, F), pub night: V, pub shore: F, pub t: F, pub edge: F, /** how bright the curtains of light in the sky are, and how tall: low, middle, high notes */ pub north: F, pub tall: [F; 3], /** the curtains, painted once for a picture: all the way round, and from the horizon up */ pub map: std::sync::Arc<Vec<V>> }
const ROUND: usize = 1440;
const HIGH: usize = 80;
const TOP: F = 0.80;
/// The angle of (y, x), good to a thousandth
#[inline(always)] fn turn(y: F, x: F) -> F { let (a, b) = (x.abs(), y.abs()); let q = a.min(b) / a.max(b).max(1e-9); let s = q * q; let r = q * (0.999_215 + s * (-0.321_175 + s * (0.146_264 - s * 0.038_986))); let r = if b > a { 1.570_796_3 - r } else { r }; let r = if x < 0. { 3.141_592_7 - r } else { r }; r.copysign(y) }
/// Point lights in fog, summed along the ray up to `t`
fn halos(o: V, d: V, t: F, l: &[Lamp]) -> V {
    let mut c = O;
    for q in l.chunks(8) { let (mut x, mut y, mut z, mut r, mut g, mut b) = ([1e6f32; 8], [0f32; 8], [0f32; 8], [0f32; 8], [0f32; 8], [0f32; 8]);
        for (j, l) in q.iter().enumerate() { (x[j], y[j], z[j], r[j], g[j], b[j]) = (l.p.x - o.x, l.p.y - o.y, l.p.z - o.z, l.c.x, l.c.y, l.c.z) }
        let mut k = [0f32; 8]; let at = |v: F| { let a = v.abs(); let y = a.min(1. / a.max(1e-9)); let q = y * y; let p = y * (0.999_215 + q * (-0.321_175 + q * (0.146_264 - q * 0.038_986))); let p = if a > 1. { 1.570_796_3 - p } else { p }; p.copysign(v) };
        for j in 0..8 { let s = x[j] * d.x + y[j] * d.y + z[j] * d.z; let h = (x[j] * x[j] + y[j] * y[j] + z[j] * z[j] - s * s).max(4e-4).sqrt(); k[j] = (at((t - s) / h) + at(s / h)) / h; }
        for j in 0..8 { c.x += k[j] * r[j]; c.y += k[j] * g[j]; c.z += k[j] * b[j]; } }
    c
}
impl Quay {
    /// Curtains of light over the harbour, as tall as the sound
    pub fn paint(&mut self) { if self.north < 0.002 { return } let m = (0..ROUND * HIGH).map(|i| self.curtain(((i % ROUND) as F / ROUND as F - 0.5) * std::f32::consts::TAU, (i / ROUND) as F / (HIGH - 1) as F * TOP)).collect(); self.map = std::sync::Arc::new(m) }
    #[inline(always)] fn aurora(&self, d: V) -> V {
        if self.map.is_empty() || d.y >= TOP - 0.01 || d.y <= 0. { return O } let a = (turn(d.x, d.z) / std::f32::consts::TAU + 0.5) * ROUND as F; let b = d.y / TOP * (HIGH - 1) as F; let (i, j) = (a as usize, b as usize); let (u, w) = (a - i as F, b - j as F); let (i, n) = (i % ROUND, (i + 1) % ROUND); let m = &self.map; let (p, q) = (j * ROUND, (j + 1) * ROUND); m[p + i].mix(m[p + n], u).mix(m[q + i].mix(m[q + n], u), w)
    }
    fn curtain(&self, az: F, up: F) -> V {
        let mut c = O; let fade = ease(TOP, TOP * 0.7, up); let round = |x: F| x;
        for k in 0..3 { let q = k as F; let foot = 0.07 + 0.085 * q + 0.075 * noise(az * 1.6 + q * 7.3 + self.t * 0.05, self.t * 0.11 + q * 3.) ; let fold = noise(az * 4.2 + q * 5.1 - self.t * 0.13, q * 9. + self.t * 0.07); let x = (round(up) - foot) / (0.10 + 0.30 * self.tall[k] * (0.4 + fold)); if x <= 0. { continue }
            let thread = noise(az * 46. + q * 13. + self.t * 0.9 + fold * 6., q * 4. + self.t * 0.2); let body = ease(0., 0.10, x) * (-x * 2.4).exp() * (0.25 + 1.5 * thread * thread) * ease(0.18, 0.75, fold + 0.35 * self.tall[k]);
            c += v(0.05, 0.95, 0.42).mix(v(0.42, 0.10, 0.95), ease(0.25, 1.1, x)) * body; }
        c * (self.north * 0.42 * fade)
    }
    pub fn fog(&self, o: V, d: V, t: F) -> V { halos(o, d, t, &self.lamps) * 0.0010 + halos(o, d, t, &self.glow) * 0.00066 }
    pub fn sky(&self, d: V) -> V {
        let e = d.y.max(0.); let mut c = self.night.mix(self.night * 0.30, 1. - (-e * 3.5).exp()) + v(0.010, 0.026, 0.040) * (self.shore * (-e * 9.).exp()) + v(0.030, 0.022, 0.014) * (self.shore * (-e * 40.).exp());
        if d.y.abs() < 0.12 && self.shore > 0. { // lamps of the far shore, in three depths
            let az = turn(d.x, d.z);
            for k in 0..3 { let n = [34., 58., 90.][k]; let a = az * n; let i = a.floor() as i32;
                for q in -1..=1 { let h = hash(i + q, k as i32, 11); if h < 0.35 { continue } let (x, y) = ((i + q) as F + 0.2 + 0.6 * hash(i + q, k as i32, 12), 0.001 + 0.030 * hash(i + q, k as i32, 13).powi(3) + 0.002 * k as F);
                    let (u, w) = ((a - x) / n, d.y - y); let r = 0.0030 - 0.0007 * k as F; let g = r * r / (r * r + u * u + w * w); let tint = [v(1., 0.62, 0.30), v(0.75, 0.88, 1.), v(1., 0.80, 0.55)][(hash(i + q, k as i32, 14) * 3.) as usize % 3]; c += tint * (g * g * g * 0.8 * self.shore * (0.2 + h * h)); } }
        }
        c + self.aurora(d)
    }
    /// What the ray sees when nothing stands in its way. `look` is asked for light that comes off the wet stone
    pub fn ground(&self, o: V, d: V, dice: &mut Dice, look: &dyn Fn(V, V, F) -> V) -> (V, F) {
        if d.y >= -1e-4 { return (self.sky(d), 1e9) }
        let t = -o.y / d.y; let p = o + d * t;
        if p.z > self.edge { let t = -(o.y + 1.6) / d.y; let p = o + d * t; // the sea
            let k = (0.10 + 14. / (t + 20.)).min(0.5); let (a, b) = dice.bell(); let s = noise(p.x * 0.7 + self.t * 0.5, p.z * 0.22) - 0.5; let n = v(a * 0.035 * k + s * 0.05 * k, 1., b * 0.10 * k + s * 0.10 * k).unit(); let mut r = d - n * (2. * d.dot(n)); r.y = r.y.abs().max(1e-3);
            let f = 0.02 + 0.98 * (1. + d.dot(n)).clamp(0., 1.).powi(5); return (self.sky(r) * f + look(p, r, t) * (f * 0.8) + self.night * 0.02, t) }
        // stone slabs, puddles that fill the joints first
        let row = (p.z / 1.35).floor(); let bx = p.x / 2.3 + 0.5 * (row as i32 & 1) as F + 0.13 * hash(row as i32, 1, 5); let (fx, fz) = (bx - bx.floor(), p.z / 1.35 - row); let id = hash(bx.floor() as i32, row as i32, 3);
        let joint = (fx.min(1. - fx) * 2.3).min(fz.min(1. - fz) * 1.35); let gap = ease(0.028, 0.006, joint);
        let low = fbm(p.x * 0.33 + 4., p.z * 0.42 - 2., 4) + 0.05 * (id - 0.5) - gap * 0.10; let pool = ease(0.60 - 0.40 * self.wet, 0.50 - 0.40 * self.wet, low);
        let fade = 1. / (1. + t * 0.05); let g = |x: F, z: F| fbm(x * 9., z * 9., 3); let e = 0.02; let h0 = g(p.x, p.z); let (sx, sz) = ((g(p.x + e, p.z) - h0) / e, (g(p.x, p.z + e) - h0) / e);
        let (a, b) = dice.bell(); let rough = mix(0.034, 0.0012, pool); let mut n = v(-sx * 0.0045 * (1. - pool) * fade + a * rough, 1., -sz * 0.0045 * (1. - pool) * fade + b * rough);
        // small waves on the pools, and the rings of a hit
        let w = noise(p.x * 3.1 + self.t * 0.9, p.z * 3.1) - noise(p.x * 3.1 - 5., p.z * 3.1 + self.t * 1.1); n.x += w * 0.0022 * pool; n.z += w * 0.0026 * pool;
        let q = p - self.ring.0; let r = q.x.hypot(q.z); let x = r - self.ring.1 * 7.; let k = (-x * x * 1.6).exp() * self.ring.2 * (x * 9.).sin() * (0.35 + 0.65 * pool); n.x += q.x / r.max(0.1) * k; n.z += q.z / r.max(0.1) * k;
        let n = n.unit(); let mut m = d - n * (2. * d.dot(n)); m.y = m.y.abs().max(2e-3); let cos = (-d.dot(n)).max(0.);
        let f = 0.025 + 0.975 * (1. - cos).clamp(0., 1.).powi(5); let f = f * mix(0.50, 1., pool) * (1. - 0.6 * gap); let up = p + v(0., 2e-3, 0.);
        let mut lit = O; for l in self.lamps.iter().chain(&self.glow) { let q = l.p - p; let r2 = q.dot(q); lit += l.c * (q.y.max(0.) / (r2.sqrt() * (r2 + 0.15))); }
        let stone = (v(0.075, 0.080, 0.088) * (0.55 + 0.45 * id + 0.5 * (h0 - 0.5))) * mix(1., 0.35, pool) * (1. - gap * 0.75);
        (stone * lit + (self.sky(m) + look(up, m, t)) * f, t)
    }
    pub fn haze(&self, c: V, t: F) -> V { let k = 1. - (-t.min(4000.) * 0.0045).exp(); c.mix(self.night * 0.6 + v(0.010, 0.022, 0.032) * self.shore, k * 0.8) }
}
pub fn wires_of(l: &Lamp, r: F, halo: F) -> Wire { Wire { a: l.p, b: l.p + v(0., 0.02, 0.), c: l.c * 3., r, halo } }
