// Clear blocks of acrylic with a photograph behind each: a film's frames as things on a table. Light is followed, not painted.
use std::{fs, io::Write, ops::*, sync::atomic::{AtomicUsize, Ordering}, thread};
#[derive(Clone, Copy, PartialEq)] struct V(f32, f32, f32);
impl Add for V { type Output = V; fn add(self, o: V) -> V { V(self.0 + o.0, self.1 + o.1, self.2 + o.2) } }
impl Sub for V { type Output = V; fn sub(self, o: V) -> V { V(self.0 - o.0, self.1 - o.1, self.2 - o.2) } }
impl Mul<f32> for V { type Output = V; fn mul(self, k: f32) -> V { V(self.0 * k, self.1 * k, self.2 * k) } }
impl Mul for V { type Output = V; fn mul(self, o: V) -> V { V(self.0 * o.0, self.1 * o.1, self.2 * o.2) } }
fn dot(a: V, b: V) -> f32 { a.0 * b.0 + a.1 * b.1 + a.2 * b.2 }
fn len(a: V) -> f32 { dot(a, a).sqrt() }
fn norm(a: V) -> V { a * (1.0 / len(a)) }
fn cross(a: V, b: V) -> V { V(a.1 * b.2 - a.2 * b.1, a.2 * b.0 - a.0 * b.2, a.0 * b.1 - a.1 * b.0) }
fn mix(a: V, b: V, t: f32) -> V { a * (1.0 - t) + b * t }
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
struct Rng(u64);
impl Rng { fn f(&mut self) -> f32 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); let x = (((self.0 >> 18) ^ self.0) >> 27) as u32; let r = (self.0 >> 59) as u32; (x.rotate_right(r) >> 8) as f32 / 16777216.0 } }
struct Tex { w: usize, h: usize, d: Vec<V> }
impl Tex {
    fn load(p: &str) -> Tex { let b = fs::read(p).unwrap(); let mut i = 0; let mut n = vec![]; while n.len() < 4 { while b[i].is_ascii_whitespace() { i += 1 } let s = i; while !b[i].is_ascii_whitespace() { i += 1 } n.push(String::from_utf8_lossy(&b[s..i]).to_string()); } i += 1; let (w, h) = (n[1].parse().unwrap(), n[2].parse().unwrap());
        let l = |v: u8| { let c = v as f32 / 255.0; if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }; Tex { w, h, d: (0..w * h).map(|k| V(l(b[i + k * 3]), l(b[i + k * 3 + 1]), l(b[i + k * 3 + 2]))).collect() } }
    fn at(&self, u: f32, v: f32) -> V { let x = (u * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.001); let y = (v * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.001); let (i, j) = (x as usize, y as usize); let (a, b) = (x - i as f32, y - j as f32); let g = |i, j| self.d[j * self.w + i]; mix(mix(g(i, j), g(i + 1, j), a), mix(g(i, j + 1), g(i + 1, j + 1), a), b) }
}
#[derive(Clone, Copy)] struct Block { c: V, h: V, r: f32, x: V, y: V, z: V, tex: usize, green: bool }   // x, y, z: its own axes
const NONE: usize = usize::MAX; const RIM: f32 = 0.035;
impl Block {
    fn new(c: V, h: V, r: f32, yaw: f32, pitch: f32, tex: usize, green: bool) -> Block { let (s, k) = yaw.sin_cos(); let (sp, cp) = pitch.sin_cos(); let x = V(k, 0.0, -s); let z0 = V(s, 0.0, k); let y = V(0.0, cp, 0.0) + z0 * sp; let z = cross(x, y); Block { c, h, r, x, y, z, tex, green } }
    fn p(&self, p: V) -> V { let q = p - self.c; V(dot(q, self.x), dot(q, self.y), dot(q, self.z)) }
    fn d(&self, d: V) -> V { V(dot(d, self.x), dot(d, self.y), dot(d, self.z)) }
    fn wd(&self, d: V) -> V { self.x * d.0 + self.y * d.1 + self.z * d.2 }
    fn wp(&self, p: V) -> V { self.wd(p) + self.c }
    fn q(&self, p: V) -> V { V(p.0.abs() - self.h.0 + self.r, p.1.abs() - self.h.1 + self.r, p.2.abs() - self.h.2 + self.r) }
    fn print(&self, p: V) -> bool { p.0.abs() < self.h.0 - RIM && p.1.abs() < self.h.1 - RIM }
    fn sdf(&self, p: V) -> f32 { let q = self.q(p); len(V(q.0.max(0.0), q.1.max(0.0), q.2.max(0.0))) + q.0.max(q.1).max(q.2).min(0.0) - self.r }
    fn normal(&self, p: V) -> V { let q = self.q(p); let m = V(q.0.max(0.0), q.1.max(0.0), q.2.max(0.0)); let l = len(m); let n = if l > 1e-6 { m * (1.0 / l) } else if q.0 > q.1 && q.0 > q.2 { V(1.0, 0.0, 0.0) } else if q.1 > q.2 { V(0.0, 1.0, 0.0) } else { V(0.0, 0.0, 1.0) }; V(n.0 * p.0.signum(), n.1 * p.1.signum(), n.2 * p.2.signum()) }
    fn enter(&self, o: V, d: V, far: f32) -> Option<f32> {
        let (mut a, mut b) = (0.0f32, far); for (o, d, h) in [(o.0, d.0, self.h.0), (o.1, d.1, self.h.1), (o.2, d.2, self.h.2)] { let i = 1.0 / d; let (t0, t1) = ((-h - o) * i, (h - o) * i); a = a.max(t0.min(t1)); b = b.min(t0.max(t1)); } if a > b { return None; }
        let mut t = a; for _ in 0..48 { let s = self.sdf(o + d * t); if s < 2e-4 { return Some(t); } t += s; if t > b + 1e-3 { return None; } } None }
    fn exit(&self, o: V, d: V) -> f32 { let mut t = 0.0; for _ in 0..48 { let s = -self.sdf(o + d * t); if s < 2e-4 { break; } t += s; } t }
}

const SIZE: [(usize, usize); 7] = [(960, 540), (960, 540), (960, 540), (540, 960), (540, 960), (540, 960), (540, 960)];
struct Scene { b: Vec<Block>, plate: Tex, full: Tex, empty: Tex, tone: Vec<f32>, matte: Tex, mz: f32 }
const F: f32 = 1256.0; const HOR: f32 = 326.0; const EYE: f32 = 1.06;          // the camera the clip was seen with, in its own 1280x720
const LAMPS: [(V, f32, f32); 2] = [(V(-0.31, 2.62, -7.8), 0.17, 9.0), (V(-5.2, 2.6, -19.0), 0.2, 7.0)];
impl Scene {
    fn at(&self, px: f32, py: f32) -> V { self.full.at(px / 1280.0, (py + 133.33) / 853.33) }
    fn behind(&self, px: f32, py: f32) -> V { if py < 0.0 { self.at(px, py) } else { let k = smooth(0.0, 60.0, py); mix(self.at(px, py), self.empty.at(px / 1280.0, py / 720.0) * 0.86, k) } }   // the quay without the man: what glass shows of the place
    fn card(&self, o: V, d: V, far: f32, r: &mut Rng) -> Option<V> { if d.2.abs() < 1e-5 { return None; } let t = (self.mz - o.2) / d.2; if t < 1e-3 || t > far { return None; } let p = o + d * t; let k = F / -self.mz; let (u, v) = ((640.0 + p.0 * k) / 1280.0, (HOR - (p.1 - EYE) * k + 133.33) / 853.33); if u < 0.0 || u > 1.0 || v < 0.0 || v > 0.999 { return None; } let a = self.matte.at(u, v).1; let a = if a <= 0.0 { 0.0 } else { 1.055 * a.powf(1.0 / 2.4) - 0.055 }; if r.f() < a { Some(self.full.at(u, v)) } else { None } }
    fn see(&self, o: V, d: V) -> V {                                            // what the place looks like along a ray that misses the blocks
        for (c, r, l) in LAMPS { let q = o - c; let b = dot(q, d); if b < 0.0 && dot(q, q) - b * b < r * r && c.2 > 0.0 { return V(1.0, 0.62, 0.30) * l; } }
        if d.2 < -0.02 { let g = if d.1 < -1e-4 { -o.1 / d.1 } else { 60.0 }; let p = o + d * g.min(60.0); if p.2 < -0.4 { let (px, py) = (640.0 + F * p.0 / -p.2, HOR - F * (p.1 - EYE) / -p.2); if px > 2.0 && px < 1278.0 && py > 1.0 && py < 718.0 { return self.behind(px, py); } let (cx, cy) = (px.clamp(4.0, 1276.0), py.clamp(3.0, 716.0)); return self.behind(cx, cy) * 0.8; } }
        if d.1 > 0.0 { mix(V(0.010, 0.026, 0.055), V(0.012, 0.045, 0.105), smooth(0.0, 0.8, d.1)) } else { V(0.018, 0.020, 0.024) }
    }
    fn near(&self, o: V, d: V, far: f32) -> (f32, usize) { let mut f = far; let mut h = NONE; for (i, b) in self.b.iter().enumerate() { if let Some(s) = b.enter(b.p(o), b.d(d), f) { if s < f { f = s; h = i; } } } (f, h) }
}
fn hemi(n: V, r: &mut Rng) -> V { let (a, b) = (r.f() * 6.2831853, r.f()); let s = b.sqrt(); let x = norm(if n.0.abs() > 0.7 { cross(V(0.0, 1.0, 0.0), n) } else { cross(V(1.0, 0.0, 0.0), n) }); let y = cross(n, x); norm(x * (a.cos() * s) + y * (a.sin() * s) + n * (1.0 - b).max(0.0).sqrt()) }
fn fresnel(c: f32, eta: f32) -> f32 { let g = eta * eta - 1.0 + c * c; if g <= 0.0 { return 1.0; } let g = g.sqrt(); let a = (g - c) / (g + c); let b = (c * (g + c) - 1.0) / (c * (g - c) + 1.0); 0.5 * a * a * (1.0 + b * b) }
fn gauss(r: &mut Rng) -> f32 { (-2.0 * (r.f().max(1e-7)).ln()).sqrt() * (6.2831853 * r.f()).cos() }
#[derive(Clone, Copy)] struct Hit { k: u32, w: [f32; 3] }   // k: film << 20 | texel
fn trace(o: V, d: V, r: &mut Rng, sc: &Scene) -> (V, Option<Hit>) { walk(o, d, r, sc, 0) }
fn walk(mut o: V, mut d: V, r: &mut Rng, sc: &Scene, first: u8) -> (V, Option<Hit>) {
    let mut l = V(0.0, 0.0, 0.0); let mut t = V(1.0, 1.0, 1.0); let mut inside = NONE;
    for depth in 0..22 {
        if inside != NONE {
            let b = &sc.b[inside]; let (lo, ld) = (b.p(o), b.d(d)); let s = b.exit(lo, ld); let p = lo + ld * s; let n = b.normal(p);
            let a = if b.green { V(4.5, 0.20, 2.6) } else { V(0.16, 0.05, 0.075) };
            if b.green { l = l + t * V(0.012, 0.62, 0.20) * (s * 2.4) }
            t = t * V((-a.0 * s).exp(), (-a.1 * s).exp(), (-a.2 * s).exp());
            if b.tex != NONE && n.2 < -0.9 && b.print(p) { let (u, v) = (p.0 / (b.h.0 - RIM) * 0.5 + 0.5, 0.5 - p.1 / (b.h.1 - RIM) * 0.5); let (w, h) = SIZE[b.tex]; let (i, j) = (((u * w as f32) as usize).min(w - 1), ((v * h as f32) as usize).min(h - 1)); let c = t * 1.02; return (l, Some(Hit { k: (b.tex as u32) << 20 | (j * w + i) as u32, w: [c.0, c.1, c.2] })); }     // the picture is lit from behind
            if n.1 < -0.9 && r.f() < 0.72 { let q = b.wp(p); let (px, py) = (640.0 + F * q.0 / -q.2, HOR + F * EYE / -q.2); return (l + t * sc.at(px, py.min(716.0)) * 0.5, None); }
            let c = dot(ld, n).clamp(0.0, 1.0); let f = fresnel(c, 1.0 / 1.49);
            if r.f() < f { d = b.wd(ld - n * (2.0 * c)); o = b.wp(p - n * 1e-3); } else { let e = 1.49f32; let k = (1.0 - e * e * (1.0 - c * c)).max(0.0).sqrt(); d = norm(b.wd(ld * e - n * (e * c - k))); o = b.wp(p + n * 1e-3); inside = NONE; }
        } else {
            let ground = if d.1 < -1e-5 { -o.1 / d.1 } else { 1e9 }; let (far, hit) = sc.near(o, d, ground); if let Some(c) = sc.card(o, d, far, r) { l = l + t * c; break; }
            if hit == NONE { l = l + t * if depth == 0 { V(-1.0, 0.0, 0.0) } else { sc.see(o, d) }; break; }
            let b = &sc.b[hit]; let (lo, ld) = (b.p(o), b.d(d)); let p = lo + ld * far; let n = b.normal(p);
            if b.tex != NONE && n.2 < -0.9 && b.print(p) { l = l + t * V(0.02, 0.022, 0.026); break; }
            let c = (-dot(ld, n)).clamp(0.0, 1.0); let f = fresnel(c, 1.49); if depth == 0 && first > 0 { t = t * if first == 1 { f } else { 1.0 - f }; }
            if if depth == 0 && first > 0 { first == 1 } else { r.f() < f } { d = b.wd(ld + n * (2.0 * c)); o = b.wp(p + n * 1e-3); } else { let e = 1.0 / 1.49f32; let k = (1.0 - e * e * (1.0 - c * c)).sqrt(); d = norm(b.wd(ld * e + n * (e * c - k))); o = b.wp(p - n * 1e-3); inside = hit; }
        }
        if depth > 6 { let q = t.0.max(t.1).max(t.2).min(0.97); if r.f() > q { break; } t = t * (1.0 / q); }
    }
    (l, None)
}
fn main() {
    let a: Vec<String> = std::env::args().collect(); let (w, h, spp): (usize, usize, usize) = (a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap()); let frames: usize = a[7].parse().unwrap(); let every: usize = a[8].parse().unwrap();
    let plate = Tex::load("tex/plate_b.ppm");
    // how bright a stone is against its neighbours: a joint between two stones mirrors less than their tops
    let lum: Vec<f32> = plate.d.iter().map(|c| 0.2 * c.0 + 0.7 * c.1 + 0.1 * c.2).collect(); let mut sum = vec![0f64; 1281 * 721]; for y in 0..720 { for x in 0..1280 { sum[(y + 1) * 1281 + x + 1] = lum[y * 1280 + x] as f64 + sum[y * 1281 + x + 1] + sum[(y + 1) * 1281 + x] - sum[y * 1281 + x]; } }
    let tone: Vec<f32> = (0..720 * 1280).map(|k: usize| { let (x, y) = (k % 1280, k / 1280); let r = 14usize; let (x0, x1, y0, y1) = (x.saturating_sub(r), (x + r + 1).min(1280), y.saturating_sub(r / 2), (y + r / 2 + 1).min(720)); let s = sum[y1 * 1281 + x1] - sum[y0 * 1281 + x1] - sum[y1 * 1281 + x0] + sum[y0 * 1281 + x0]; (lum[k] / (s as f32 / ((x1 - x0) * (y1 - y0)) as f32 + 0.004)).clamp(0.25, 2.2) }).collect();
    let mut b = vec![]; let mut mz = -3.6f32; let top: f32 = a[6].parse().unwrap();                                                    // what stands on the quay: one line each
    for l in fs::read_to_string(&a[5]).unwrap().lines() { let v: Vec<f32> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect(); if l.starts_with("man") { mz = v[0]; } else if v.len() >= 10 { let k = v[9] as i32; b.push(Block::new(V(v[0], v[1], v[2]), V(v[3], v[4], v[5]), v[6], v[7], v[8], if k >= 0 { k as usize } else { NONE }, k == -2)); } }
    let sc = Scene { b, plate, full: Tex::load("tex/quay.ppm"), empty: Tex::load("tex/plate2.ppm"), tone, matte: Tex::load("tex/quaymatte.ppm"), mz };
    // the films: which frame of each is seen at frame n of the loop, and how the loop closes
    let film: Vec<Vec<u8>> = (0..7).map(|k| fs::read(format!("play/t{k}.rgb")).unwrap_or_default()).collect(); let lut: Vec<f32> = (0..256).map(|v| { let c = v as f32 / 255.0; if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }).collect();
    let shift = [0usize, 24, 0, 24, 70, 142, 0]; let at = |k: usize, n: usize| -> (usize, usize, f32) { let close = 10usize; let i = (n + shift[k]) % frames; let left = frames - i; let m = if left <= close { (close - left + 1) as f32 / (close + 1) as f32 } else { 0.0 }; if k == 3 || k == 5 { let p = film[k].len() / 1555200; (i % p, 0, m) } else { (i + close, (i + close).saturating_sub(frames).min(close), m) } };
    let next = AtomicUsize::new(0); let eye = V(0.0, EYE, 0.0); let list: Vec<usize> = (0..frames).step_by(every).collect(); let nf = list.len();
    let enc = |v: f32| { let v = if v > 0.75 { 0.75 + 0.25 * (1.0 - (-(v - 0.75) / 0.25).exp()) } else { v.max(0.0) }; (if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0 };
    let rows: Vec<Vec<(usize, Vec<u8>)>> = thread::scope(|s| { let hs: Vec<_> = (0..thread::available_parallelism().unwrap().get()).map(|_| s.spawn(|| { let mut out = vec![]; loop { let y = next.fetch_add(1, Ordering::Relaxed); if y >= h { break out; }
        let mut still = vec![V(0.0, 0.0, 0.0); w]; let mut hits: Vec<Hit> = vec![]; let mut end = vec![0usize; w];
        for x in 0..w { let mut rg = Rng((y * w + x) as u64 * 9781 + 777); for _ in 0..4 { rg.f(); } let mut c = V(0.0, 0.0, 0.0); let mut mine: Vec<Hit> = vec![]; let q = 1.0 / spp as f32; let mut add = |hit: Option<Hit>, g: f32| if let Some(z) = hit { mine.push(Hit { k: z.k, w: [z.w[0] * g * q, z.w[1] * g * q, z.w[2] * g * q] }); };
            for _ in 0..spp { let (px, py) = ((x as f32 + rg.f()) / w as f32 * 1280.0, (y as f32 + rg.f()) / h as f32 * 853.33 - 133.33); let d = norm(V((px - 640.0) / F, (HOR - py) / F, -1.0)); let base = sc.at(px, py);
                let (mut l, hit) = walk(eye, d, &mut rg, &sc, 2);
                if l.0 >= 0.0 { add(hit, 1.0); if sc.near(eye, d, if d.1 < -1e-5 { -eye.1 / d.1 } else { 1e9 }).1 != NONE && sc.card(eye, d, -sc.mz * 1.2, &mut Rng(1)).is_none() { let (m, hit) = walk(eye, d, &mut rg, &sc, 1); l = l + m; add(hit, 1.0); } }
                else { l = base; let quay = 360.0 + (px - 230.0) * 0.2857;
                    if py > HOR + 24.0 && py > quay - 2.0 && d.1 < 0.0 { let p = eye + d * (-eye.1 / d.1) + V(0.0, 2e-3, 0.0); let k = sc.tone[(py.max(0.0) as usize).min(719) * 1280 + (px as usize).min(1279)]; let f = (0.05 + 0.95 * (1.0 + d.1).powi(5)).min(0.6) * (0.35 + 0.65 * k);
                        let m = norm(V(gauss(&mut rg) * 0.045, 1.0, gauss(&mut rg) * 0.045)); let mut q2 = d - m * (2.0 * dot(d, m)); if q2.1 < 0.01 { q2.1 = 0.01; q2 = norm(q2); }
                        let sp = if sc.near(p, q2, 1e9).1 != NONE { let (v, hit) = trace(p, q2, &mut rg, &sc); add(hit, f); v + base * 0.25 } else { base };
                        let e = hemi(V(0.0, 1.0, 0.0), &mut rg); let df = if sc.near(p, e, 1e9).1 != NONE { let (v, hit) = trace(p, e, &mut rg, &sc); add(hit, 0.10 * k * (1.0 - f)); v * (0.10 * k) + base * 0.35 } else { base }; l = sp * f + df * (1.0 - f); } }
                let m = l.0.max(l.1).max(l.2); c = c + if m > 6.0 { l * (6.0 / m) } else { l }; }
            still[x] = c * q; mine.sort_unstable_by_key(|z| z.k); let start = hits.len(); for z in mine { if hits.len() > start && hits[hits.len() - 1].k == z.k { let n = hits.len() - 1; for i in 0..3 { hits[n].w[i] += z.w[i]; } } else { hits.push(z); } } end[x] = hits.len(); }
        let mut row = vec![0u8; nf * w * 3];
        for (g, n) in list.iter().enumerate() { let when: Vec<(usize, usize, f32)> = (0..7).map(|k| at(k, *n)).collect(); let mut z0 = 0; for x in 0..w { let mut c = [still[x].0, still[x].1, still[x].2];
                for z in &hits[z0..end[x]] { let k = (z.k >> 20) as usize; let i = (z.k & 0xfffff) as usize * 3; let (n0, n1, m) = when[k]; let p = &film[k][n0 * 1555200 + i..][..3]; if m > 0.0 { let q = &film[k][n1 * 1555200 + i..][..3]; for j in 0..3 { c[j] += z.w[j] * (lut[p[j] as usize] * (1.0 - m) + lut[q[j] as usize] * m); } } else { for j in 0..3 { c[j] += z.w[j] * lut[p[j] as usize]; } } } z0 = end[x];
                let mut gr = Rng((y * 7919 + x * 104729) as u64 + 5); gr.f(); gr.f(); let grain = (gr.f() + gr.f() - 1.0) * 2.4; for j in 0..3 { row[(g * w + x) * 3 + j] = (enc(c[j]) + grain + 0.5).clamp(0.0, 255.0) as u8; } } }
        out.push((y, row)); } })).collect(); hs.into_iter().map(|h| h.join().unwrap()).collect() });
    let mut by: Vec<Vec<u8>> = vec![vec![]; h]; for (y, row) in rows.into_iter().flatten() { by[y] = row; } let mut f = std::io::BufWriter::with_capacity(1 << 20, fs::File::create(&a[1]).unwrap());
    for g in 0..nf { for y in 0..h { f.write_all(&by[y][g * w * 3..(g + 1) * w * 3]).unwrap(); } }
}
