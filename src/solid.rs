//! Things a ray can meet: hulls (cut from planes), letters cast in glass, flat words of light, balls. And light beams, which it only passes.
use crate::base::*;
#[derive(Clone, Copy)]
pub struct Place { pub m: [V; 3], pub p: V }
impl Place {
    pub fn at(p: V) -> Self { Place { m: [v(1., 0., 0.), UP, v(0., 0., 1.)], p } }
    /// turned about y, then x, then z
    pub fn turned(p: V, y: F, x: F, z: F) -> Self {
        let ((sy, cy), (sx, cx), (sz, cz)) = (y.sin_cos(), x.sin_cos(), z.sin_cos());
        let r = |a: V| { let b = v(a.x * cz - a.y * sz, a.x * sz + a.y * cz, a.z); let c = v(b.x, b.y * cx - b.z * sx, b.y * sx + b.z * cx); v(c.x * cy + c.z * sy, c.y, -c.x * sy + c.z * cy) };
        Place { m: [r(v(1., 0., 0.)), r(UP), r(v(0., 0., 1.))], p }
    }
    #[inline(always)] pub fn into(&self, d: V) -> V { v(self.m[0].dot(d), self.m[1].dot(d), self.m[2].dot(d)) }
    #[inline(always)] pub fn out(&self, d: V) -> V { self.m[0] * d.x + self.m[1] * d.y + self.m[2] * d.z }
}
#[derive(Clone, Copy)]
pub enum Shape {
    Ball(F),
    /// planes [from, to) of the scene: inside where n·x <= k
    Hull(u32, u32),
    /// word, size of an em, half the thickness, rounding of the edge
    Glyph(u32, F, F, F),
    /// word, size of an em
    Flat(u32, F),
}
#[derive(Clone, Copy, PartialEq)]
pub enum Stuff { Glass(V), Paint(V), Light(V) }
#[derive(Clone, Copy)]
pub struct Solid { pub at: Place, pub shape: Shape, pub stuff: Stuff, pub lo: V, pub hi: V, /** words and wires inside the glass: solids [from, to) of `inner` */ pub inner: (u32, u32) }
#[derive(Clone, Copy)]
pub struct Beam { pub a: V, pub b: V, pub r: F, pub halo: F, pub c: V, pub fog: bool }

pub struct Tree { nodes: Vec<Node>, pub order: Vec<u32> }
#[derive(Clone, Copy)]
struct Node { lo: V, hi: V, /** right child, or first item */ a: u32, /** items; 0 for a branch */ n: u32 }
impl Tree {
    pub fn new(b: &[(V, V)]) -> Tree {
        let mut t = Tree { nodes: vec![], order: (0..b.len() as u32).collect() }; if !b.is_empty() { let mut o = std::mem::take(&mut t.order); t.grow(b, &mut o, 0); t.order = o; } t
    }
    fn grow(&mut self, b: &[(V, V)], o: &mut [u32], base: usize) {
        let far = v(1e30, 1e30, 1e30); let (mut lo, mut hi, mut cl, mut ch) = (far, -far, far, -far);
        for &i in o.iter() { let (l, h) = b[i as usize]; lo = lo.lo(l); hi = hi.hi(h); let c = l + h; cl = cl.lo(c); ch = ch.hi(c); }
        let me = self.nodes.len(); self.nodes.push(Node { lo, hi, a: base as u32, n: o.len() as u32 }); if o.len() <= 2 { return }
        let e = ch - cl; let k = if e.x > e.y && e.x > e.z { 0 } else if e.y > e.z { 1 } else { 2 }; let m = o.len() / 2;
        o.select_nth_unstable_by(m, |&p, &q| { let f = |i: u32| (b[i as usize].0 + b[i as usize].1).get(k); f(p).total_cmp(&f(q)) });
        let (l, r) = o.split_at_mut(m); self.grow(b, l, base); let right = self.nodes.len() as u32; self.grow(b, r, base + m); self.nodes[me].a = right; self.nodes[me].n = 0;
    }
    /// Calls `f` with every item whose box the ray meets before `t`; `f` returns the new `t`
    #[inline(always)] pub fn walk(&self, o: V, d: V, mut t: F, mut f: impl FnMut(u32, F) -> F) {
        if self.nodes.is_empty() { return } let iv = v(1. / d.x, 1. / d.y, 1. / d.z); let mut st = [0u32; 40]; let mut n = 1;
        while n > 0 { n -= 1; let i = st[n] as usize; let k = &self.nodes[i];
            let (p, q) = ((k.lo - o) * iv, (k.hi - o) * iv); let (l, h) = (p.lo(q), p.hi(q)); let (a, b) = (l.max().max(0.), h.x.min(h.y).min(h.z).min(t)); if !(a <= b) { continue }
            if k.n > 0 { for &x in &self.order[k.a as usize..(k.a + k.n) as usize] { t = f(x, t) } }
            else { let (l, r) = (i as u32 + 1, k.a); let near = { let (x, y) = (&self.nodes[l as usize], &self.nodes[r as usize]); (x.lo + x.hi).dot(d) < (y.lo + y.hi).dot(d) }; if near { st[n] = r; st[n + 1] = l } else { st[n] = l; st[n + 1] = r } n += 2 }
        }
    }
}
/// A box with its edges cut off, as planes
pub fn block(h: V, cut: F) -> Vec<(V, F)> {
    let mut p = vec![]; let s = [1., -1.];
    for a in s { p.push((v(a, 0., 0.), h.x)); p.push((v(0., a, 0.), h.y)); p.push((v(0., 0., a), h.z)); }
    if cut > 0. { let q = 0.5f32.sqrt(); for a in s { for b in s { p.push((v(a * q, b * q, 0.), (h.x + h.y - cut) * q)); p.push((v(a * q, 0., b * q), (h.x + h.z - cut) * q)); p.push((v(0., a * q, b * q), (h.y + h.z - cut) * q)); } } }
    p
}
