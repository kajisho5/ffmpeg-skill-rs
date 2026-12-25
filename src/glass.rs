//! The deck: every frame of the video is a sheet of glass. A ray adds up the light of all sheets and edges it passes, sixteen at a time.
use crate::base::*;
pub const K: usize = 16;
type A = [F; K];
const Z: A = [0.; K];
#[derive(Clone, Copy)]
pub struct Sheet {
    pub c: V, pub x: V, pub y: V,
    /// half the width and the height
    pub w: F, pub h: F,
    /// colour of the edge and of the picture in it
    pub rim: V, pub ink: V,
    /// the picture: moved, turned and sized on this sheet
    pub ox: F, pub oy: F, pub turn: F, pub em: F,
    /// how much of the inside of the shape is filled, and how wide its outline is
    pub fill: F, pub line: F, pub word: u32,
}
impl Default for Sheet { fn default() -> Self { Sheet { c: O, x: v(1., 0., 0.), y: UP, w: 1.6, h: 0.9, rim: ONE * 0.2, ink: O, ox: 0., oy: 0., turn: 0., em: 1., fill: 0.05, line: 0.008, word: 0 } } }
struct Pack { c: [A; 3], x: [A; 3], y: [A; 3], n: [A; 3], w: A, h: A, rim: [A; 3], ink: [A; 3], ox: A, oy: A, cs: A, sn: A, em: A, fill: A, line: A, x0: A, y1: A, iu: A, wm: A, hm: A, row: [u32; K], from: [u32; K], edges: bool, inked: bool, mid: V, rad: F }
struct Wires { a: [A; 3], e: [A; 3], c: [A; 3], r: A, halo: A, mid: V, rad: F }
#[derive(Clone, Copy)]
pub struct Wire { pub a: V, pub b: V, pub c: V, pub r: F, pub halo: F }
#[derive(Clone, Copy)]
struct Group { mid: V, rad: F, from: u32, to: u32 }
#[derive(Default)]
pub struct Deck { packs: Vec<Pack>, wires: Vec<Wires>, pg: Vec<Group>, wg: Vec<Group>, /** the same, one by one */ pub ones: Vec<Sheet>, pub lines: Vec<Wire> }
fn groups(b: &[(V, F)]) -> Vec<Group> { b.chunks(10).enumerate().map(|(i, q)| { let mid = q.iter().fold(O, |a, x| a + x.0) * (1. / q.len() as F); Group { mid, rad: q.iter().map(|x| (x.0 - mid).len() + x.1).fold(0., F::max), from: i as u32 * 10, to: i as u32 * 10 + q.len() as u32 } }).collect() }
#[inline(always)] fn miss(mid: V, rad: F, o: V, d: V, far: F) -> bool { let m = mid - o; let t = m.dot(d); t < -rad || t - rad > far || m.dot(m) - t * t > rad * rad }
/// How far from its middle a sheet can be seen
#[inline(always)] fn reach(s: &Sheet) -> F { s.w.hypot(s.h) + if s.rim.max() > 0. { 0.30 } else { 0. } }
fn put(a: &mut [A; 3], j: usize, p: V) { a[0][j] = p.x; a[1][j] = p.y; a[2][j] = p.z; }
/// Signs that are near each other in the air stand near each other in the list, so that a ray can leave out most of them
pub fn tidy(s: &mut [Sheet]) {
    if s.len() <= K { return } let (mut l, mut h) = (s[0].c, s[0].c); for q in s.iter() { l = l.lo(q.c); h = h.hi(q.c) } let e = h - l; let k = if e.x > e.y && e.x > e.z { 0 } else if e.y > e.z { 1 } else { 2 };
    let m = (s.len() / 2 + K - 1) / K * K; if m >= s.len() { return } s.select_nth_unstable_by(m, |p, q| p.c.get(k).total_cmp(&q.c.get(k))); let (a, b) = s.split_at_mut(m); tidy(a); tidy(b)
}
/// What a ray found among the sheets
#[derive(Clone, Copy, Default)]
pub struct Seen { pub light: V, pub sheets: F, pub first: F, pub normal: V }
impl Deck {
    /// To be called when everything is in
    pub fn close(mut self) -> Deck { self.pg = groups(&self.packs.iter().map(|p| (p.mid, p.rad)).collect::<Vec<_>>()); self.wg = groups(&self.wires.iter().map(|p| (p.mid, p.rad)).collect::<Vec<_>>()); self }
    /// Neighbours in the list should be neighbours in the air
    pub fn sheets(&mut self, words: &[Word], s: &[Sheet]) { self.ones.extend_from_slice(s); self.pack(words, s) }
    fn pack(&mut self, words: &[Word], s: &[Sheet]) {
        for q in s.chunks(K) {
            let mut p = Pack { c: [Z; 3], x: [Z; 3], y: [Z; 3], n: [Z; 3], w: [-1.; K], h: [-1.; K], rim: [Z; 3], ink: [Z; 3], ox: Z, oy: Z, cs: [1.; K], sn: Z, em: [1.; K], fill: Z, line: [0.01; K], x0: Z, y1: Z, iu: Z, wm: [1.; K], hm: [1.; K], row: [4; K], from: [0; K], edges: false, inked: false, mid: O, rad: 0. };
            for j in 0..K { let s = &q[j.min(q.len() - 1)]; let w = &words[s.word as usize]; let real = j < q.len();
                put(&mut p.c, j, s.c); put(&mut p.x, j, s.x); put(&mut p.y, j, s.y); put(&mut p.n, j, s.x.cross(s.y)); if real { put(&mut p.ink, j, s.ink); put(&mut p.rim, j, s.rim); p.w[j] = s.w; p.h[j] = s.h; p.edges |= s.rim.max() > 0.; p.inked |= s.ink.max() > 0.; p.mid += s.c * (1. / q.len() as F); }
                p.ox[j] = s.ox; p.oy[j] = s.oy; (p.sn[j], p.cs[j]) = s.turn.sin_cos(); p.em[j] = s.em; p.fill[j] = s.fill; p.line[j] = s.line; p.x0[j] = w.x0; p.y1[j] = w.y1; p.iu[j] = 1. / w.u; p.wm[j] = (w.w - 2) as F; p.hm[j] = (w.h - 2) as F; p.row[j] = w.w as u32; p.from[j] = w.from; }
            p.rad = q.iter().map(|s| (s.c - p.mid).len() + s.w.hypot(s.h)).fold(0., F::max) + if p.edges { 0.30 } else { 0. }; self.packs.push(p);
        }
    }
    /// Loose wires (sparks): neighbours are packed together first, so that a ray can leave most of them out
    pub fn loose(&mut self, w: &mut [Wire]) {
        fn split(w: &mut [Wire]) { if w.len() <= K { return } let (mut l, mut h) = (w[0].a, w[0].a); for q in w.iter() { l = l.lo(q.a); h = h.hi(q.a) } let e = h - l; let k = if e.x > e.y && e.x > e.z { 0 } else if e.y > e.z { 1 } else { 2 };
            let m = (w.len() / 2 + K - 1) / K * K; if m >= w.len() { return } w.select_nth_unstable_by(m, |p, q| p.a.get(k).total_cmp(&q.a.get(k))); let (a, b) = w.split_at_mut(m); split(a); split(b) }
        split(w); self.wires(w)
    }
    pub fn wires(&mut self, w: &[Wire]) { self.lines.extend_from_slice(w); self.bundle(w) }
    fn bundle(&mut self, w: &[Wire]) {
        for q in w.chunks(K) {
            let mut p = Wires { a: [Z; 3], e: [Z; 3], c: [Z; 3], r: [1e-3; K], halo: [1e-2; K], mid: O, rad: 0. };
            for (j, s) in q.iter().enumerate() { put(&mut p.a, j, s.a); put(&mut p.e, j, s.b - s.a); put(&mut p.c, j, s.c); p.r[j] = s.r; p.halo[j] = s.halo; p.mid += (s.a + s.b) * (0.5 / q.len() as F); }
            for j in q.len()..K { put(&mut p.a, j, q[0].a); p.e[0][j] = 1e-3; }
            p.rad = q.iter().map(|s| (s.a - p.mid).len().max((s.b - p.mid).len()) + s.halo * 7.).fold(0., F::max); self.wires.push(p);
        }
    }
    /// Everything that reaches between two planes through the eye (their normals point inwards)
    pub fn between(&self, o: V, a: V, b: V, to: &mut Deck) {
        to.ones.clear(); to.lines.clear();
        to.ones.extend(self.ones.iter().filter(|s| { let q = s.c - o; let r = -reach(s); q.dot(a) > r && q.dot(b) > r }));
        to.lines.extend(self.lines.iter().filter(|w| { let (p, q) = (w.a - o, w.b - o); let r = -7. * w.halo; p.dot(a).max(q.dot(a)) > r && p.dot(b).max(q.dot(b)) > r }));
    }
    /// Made ready to be asked, without a search: it is small
    pub fn ready(&mut self, words: &[Word]) { self.packs.clear(); self.wires.clear(); let (s, w) = (std::mem::take(&mut self.ones), std::mem::take(&mut self.lines)); let mut s = s; let glass = { let mut n = 0; for i in 0..s.len() { if s[i].rim.max() > 0. { s.swap(i, n); n += 1 } } n }; self.pack(words, &s[..glass]); self.pack(words, &s[glass..]); self.bundle(&w); (self.ones, self.lines) = (s, w); let all = |n: usize| vec![Group { mid: O, rad: 1e9, from: 0, to: n as u32 }]; self.pg = all(self.packs.len()); self.wg = all(self.wires.len()); }
    /// `px` is how wide a pixel is one metre away
    pub fn look(&self, atlas: &[F], o: V, d: V, far: F, px: F) -> Seen {
        let mut s = Seen { first: far, ..Default::default() }; let (mut r, mut g, mut b, mut n) = (0f32, 0f32, 0f32, 0f32);
        for g_ in &self.wg { if miss(g_.mid, g_.rad, o, d, far) { continue } for p in &self.wires[g_.from as usize..g_.to as usize] {
            if miss(p.mid, p.rad, o, d, far) { continue }
            let mut k = Z;
            for j in 0..K {
                let (wx, wy, wz) = (o.x - p.a[0][j], o.y - p.a[1][j], o.z - p.a[2][j]); let (ex, ey, ez) = (p.e[0][j], p.e[1][j], p.e[2][j]);
                let (bb, cc) = (d.x * ex + d.y * ey + d.z * ez, ex * ex + ey * ey + ez * ez); let (dd, ee) = (d.x * wx + d.y * wy + d.z * wz, ex * wx + ey * wy + ez * wz);
                let den = (cc - bb * bb).max(cc * 1e-3); let u = ((ee - bb * dd) / den).max(0.).min(1.); let t = (bb * u - dd).max(0.).min(far);
                let (x, y, z) = (wx + d.x * t - ex * u, wy + d.y * t - ey * u, wz + d.z * t - ez * u); let q = x * x + y * y + z * z;
                let f = px * t * 0.62; let rr = p.r[j] * p.r[j]; let re = rr + f * f; let long = (cc / den).sqrt().min(5.);
                let core = 1. / (1. + q / re); let soft = 1. / (1. + q / (p.halo[j] * p.halo[j]));
                k[j] = (core * core * (rr / re).sqrt() + soft * soft * soft * 0.045) * long;
            }
            for j in 0..K { r += k[j] * p.c[0][j]; g += k[j] * p.c[1][j]; b += k[j] * p.c[2][j]; }
        } }
        for g_ in &self.pg { if miss(g_.mid, g_.rad, o, d, far) { continue } for p in &self.packs[g_.from as usize..g_.to as usize] {
            if miss(p.mid, p.rad, o, d, far) { continue }
            let (mut tt, mut fu, mut fv, mut hit, mut dn, mut k) = (Z, Z, Z, Z, Z, Z); let mut at = [0u32; K];
            for j in 0..K {
                let (nx, ny, nz) = (p.n[0][j], p.n[1][j], p.n[2][j]); let (mx, my, mz) = (o.x - p.c[0][j], o.y - p.c[1][j], o.z - p.c[2][j]);
                let den = d.x * nx + d.y * ny + d.z * nz; let mn = mx * nx + my * ny + mz * nz; let u0 = mx * p.x[0][j] + my * p.x[1][j] + mz * p.x[2][j]; let v0 = mx * p.y[0][j] + my * p.y[1][j] + mz * p.y[2][j];
                let du = d.x * p.x[0][j] + d.y * p.x[1][j] + d.z * p.x[2][j]; let dv = d.x * p.y[0][j] + d.y * p.y[1][j] + d.z * p.y[2][j];
                let t = -mn / den; let (u, v) = (u0 + du * t, v0 + dv * t); let ok = (t > 1e-3) & (t < far) & (u.abs() < p.w[j]) & (v.abs() < p.h[j]); hit[j] = if ok { 1. } else { 0. }; tt[j] = if ok { t } else { 1e9 }; dn[j] = den.abs();
                let (a, c) = (u - p.ox[j], v - p.oy[j]); let ie = 1. / p.em[j]; let (a, c) = ((a * p.cs[j] + c * p.sn[j]) * ie, (c * p.cs[j] - a * p.sn[j]) * ie);
                let (a, c) = ((a - p.x0[j]) * p.iu[j] - 0.5, (p.y1[j] - c) * p.iu[j] - 0.5); let (a, c) = (a.max(0.).min(p.wm[j]), c.max(0.).min(p.hm[j]));
                // SAFETY: both lie between 0 and the size of the word
                let (i, q) = unsafe { (a.to_int_unchecked::<i32>(), c.to_int_unchecked::<i32>()) }; at[j] = p.from[j] + q as u32 * p.row[j] + i as u32; fu[j] = a - i as F; fv[j] = c - q as F;
            }
            if p.edges { // the four edges: how near the ray passes to each line of light
                for j in 0..K {
                    let (nx, ny, nz) = (p.n[0][j], p.n[1][j], p.n[2][j]); let (mx, my, mz) = (o.x - p.c[0][j], o.y - p.c[1][j], o.z - p.c[2][j]);
                    let den = d.x * nx + d.y * ny + d.z * nz; let mn = mx * nx + my * ny + mz * nz; let u0 = mx * p.x[0][j] + my * p.x[1][j] + mz * p.x[2][j]; let v0 = mx * p.y[0][j] + my * p.y[1][j] + mz * p.y[2][j];
                    let du = d.x * p.x[0][j] + d.y * p.x[1][j] + d.z * p.x[2][j]; let dv = d.x * p.y[0][j] + d.y * p.y[1][j] + d.z * p.y[2][j]; let md = mx * d.x + my * d.y + mz * d.z; let (w, h) = (p.w[j], p.h[j]);
                    let edge = |away: F, e0: F, de: F, d0: F, dd: F, half: F, size: F| { // an edge along one axis, `away` along the other
                        let q = (1. - de * de).max(1e-4); let dist = (d0 - away) * den - mn * dd; let dq = md - away * dd; let s = (e0 - de * dq) / q; let over = (s.abs() - half).max(0.); let sc = s.max(-half).min(half); let t = de * sc - dq; let r2 = dist * dist / q + over * over * q;
                        let f = px * t.max(0.) * 0.62; let re = 2.0e-5 + f * f; let core = 1. / (1. + r2 / re); let soft = 1. / (1. + r2 * 400.); let on = if (t > 0.) & (t < far) & (size > 0.) { 1. } else { 0. }; on * (core * core * (2.0e-5 / re).sqrt() + soft * soft * soft * 0.045) * (1. / q).sqrt().min(5.) };
                    k[j] = edge(h, u0, du, v0, dv, w, w) + edge(-h, u0, du, v0, dv, w, w) + edge(w, v0, dv, u0, du, h, h) + edge(-w, v0, dv, u0, du, h, h);
                }
                for j in 0..K { r += k[j] * p.rim[0][j]; g += k[j] * p.rim[1][j]; b += k[j] * p.rim[2][j]; }
            }
            let (mut any, mut near, mut who) = (0f32, 1e9f32, 0); for j in 0..K { any += hit[j]; near = near.min(tt[j]) } if any == 0. { continue }
            if p.edges { n += any; if near < s.first { for j in 0..K { if tt[j] == near { who = j } } s.first = near; s.normal = v(p.n[0][who], p.n[1][who], p.n[2][who]); } } if !p.inked { continue }
            let (mut q0, mut q1, mut q2, mut q3) = (Z, Z, Z, Z);
            // SAFETY: `at` points at least one row and one column before the end of its word
            for j in 0..K { let i = at[j] as usize; unsafe { q0[j] = *atlas.get_unchecked(i); q1[j] = *atlas.get_unchecked(i + 1); let i = i + p.row[j] as usize; q2[j] = *atlas.get_unchecked(i); q3[j] = *atlas.get_unchecked(i + 1); } }
            for j in 0..K {
                let x = q0[j] + (q1[j] - q0[j]) * fu[j]; let y = q2[j] + (q3[j] - q2[j]) * fu[j]; let q = (x + (y - x) * fv[j]) * p.em[j];
                let f = px * tt[j].min(1e4) * 0.6 / dn[j].max(0.12); let l2 = p.line[j] * p.line[j]; let le = l2 + f * f; let a = 1. / (1. + q * q / le); let c = 1. / (1. + q * q * 60.);
                let inside = (0.5 - q / (f + 0.004)).max(0.).min(1.); k[j] = hit[j] * (a * a * (l2 / le).sqrt() + c * c * 0.0045 + inside * p.fill[j]);
            }
            for j in 0..K { r += k[j] * p.ink[0][j]; g += k[j] * p.ink[1][j]; b += k[j] * p.ink[2][j]; }
        } }
        s.light = v(r, g, b); s.sheets = n; s
    }
}
