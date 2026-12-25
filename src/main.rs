//! The film of ffmpeg-skill 5. No footage, no photographs, no GPU, no libraries: every pixel is computed here.
#![allow(dead_code)]
mod base; mod glass; mod place; mod solid; mod film;
use base::*; use std::{io::Write, sync::atomic::*, thread};
pub struct Cam { pub o: V, pub to: V, pub roll: F, /** half the picture's width one metre away */ pub wide: F }
pub struct Moment { pub deck: glass::Deck, pub quay: place::Quay, pub cam: Cam, pub gain: F, /** how far the lens pulls the colours apart */ pub split: F }
/// The camera, the sheets and the light of a few instants while the shutter is open
fn draw(kit: &film::Kit, t: F, w: usize, h: usize, spp: usize, shutter: F) -> (Vec<V>, F) {
    let turn = (t * 60. + 0.5) as u32; let n = spp * 3; let made: Vec<_> = thread::scope(|s| { let hs: Vec<_> = (0..4).map(|k| s.spawn(move || (k..n).step_by(4).map(|i| (i, film::moment(kit, t + shutter * (i as F + 0.5) / n as F))).collect::<Vec<_>>())).collect(); hs.into_iter().flat_map(|h| h.join().unwrap()).collect() }); let mut m: Vec<Option<Moment>> = (0..n).map(|_| None).collect(); for (i, q) in made { m[i] = Some(q) } let mut m: Vec<Moment> = m.into_iter().map(|q| q.unwrap()).collect(); let mid = m.len() / 2; m[mid].quay.paint(); let map = m[mid].quay.map.clone(); for q in &mut m { q.quay.map = map.clone() } let next = AtomicUsize::new(0); let mut out = vec![O; w * h];
    let rows: Vec<(usize, Vec<V>)> = thread::scope(|s| { let hs: Vec<_> = (0..thread::available_parallelism().map_or(4, |n| n.get())).map(|_| s.spawn(|| { let mut mine = vec![]; loop { let y = next.fetch_add(BAND, Ordering::Relaxed); if y >= h { return mine } mine.push((y, band(turn, &kit.words, &kit.atlas, &m, y, (y + BAND).min(h), w, h))) } })).collect(); hs.into_iter().flat_map(|h| h.join().unwrap()).collect() });
    for (y, r) in rows { out[y * w..y * w + r.len()].copy_from_slice(&r) } (out, m[0].split)
}
const BAND: usize = 12;
const WINDOW: usize = 16;
/// A few rows, one instant after the other, so that each instant's sheets stay close at hand. A pixel takes one of every three instants
fn band(turn: u32, words: &[Word], atlas: &[F], ms: &[Moment], y0: usize, y1: usize, w: usize, h: usize) -> Vec<V> {
    let mut sum = vec![O; (y1 - y0) * w]; let e0 = 2. / w as F; let n = ms.len() / 3; let first: Vec<(usize, F, F)> = (0..sum.len()).map(|k| { let mut d = Dice::new((y0 * w + k) as u32, 77 + turn * 131); let j = (d.f(), d.f()); (d.next() as usize % 3, j.0, j.1) }).collect();
    // after a few instants, only pixels that still change go on: the least and the most each one has seen, as the eye would
    let test = n; let mut seen = vec![(9f32, -9f32); sum.len()]; let mut on = vec![true; sum.len()]; let mut took = vec![n; sum.len()];
    let (mut row, mut near) = (glass::Deck::default(), glass::Deck::default());
    for (s, m) in ms.iter().enumerate() { let i = s / 3; let c = &m.cam; let e = e0 * c.wide; let f = (c.to - c.o).unit(); let r0 = UP.cross(f).unit(); let u0 = f.cross(r0); let (sn, cs) = c.roll.sin_cos(); let (r, u) = (r0 * cs + u0 * sn, u0 * cs - r0 * sn);
        if s == test * 3 && test < n { let rough: Vec<bool> = seen.iter().map(|q| q.1 - q.0 > 0.035).collect(); let hh = y1 - y0; for y in 0..hh { for x in 0..w { on[y * w + x] = (y.saturating_sub(1)..(y + 2).min(hh)).any(|j| (x.saturating_sub(1)..(x + 2).min(w)).any(|i| rough[j * w + i])); if !on[y * w + x] { took[y * w + x] = test } } } }
        let ray = |x: usize, y: usize| f + r * ((x as F - w as F * 0.5) * e) - u * ((y as F - h as F * 0.5) * e); let inward = |a: V, b: V, mid: V| { let n = a.cross(b).unit(); if n.dot(mid) < 0. { -n } else { n } }; let whole = ray(w / 2, (y0 + y1) / 2);
        m.deck.between(c.o, inward(ray(0, y0), ray(w, y0), whole), inward(ray(0, y1), ray(w, y1), whole), &mut row);
        for x0 in (0..w).step_by(WINDOW) { let x1 = (x0 + WINDOW).min(w); let mid = ray((x0 + x1) / 2, (y0 + y1) / 2); row.between(c.o, inward(ray(x0, y0), ray(x0, y1), mid), inward(ray(x1, y0), ray(x1, y1), mid), &mut near); near.ready(words);
        for y in y0..y1 { for x in x0..x1 { let k = (y - y0) * w + x; let q = &mut sum[k]; if !on[k] { continue } let (off, jx, jy) = first[k]; if (off + i) % 3 != s % 3 { continue } let mut dice = Dice::new((y * w + x) as u32, 1000 + s as u32 + turn * 997); let (a, b) = ((jx + 0.754_877_7 * i as F).fract(), (jy + 0.569_840_3 * i as F).fract());
            let d = (f + r * ((x as F + a - w as F * 0.5) * e) - u * ((y as F + b - h as F * 0.5) * e)).unit(); let z = see(atlas, m, &near, c.o, d, e, &mut dice, if i % 2 == 0 { n as F / n.div_ceil(2) as F } else { 0. }) * m.gain; let z = v(z.x.min(60.), z.y.min(60.), z.z.min(60.)); *q += z; if i < test { let l = z.max(); let l = (l / (l + 0.35)).sqrt(); seen[k].0 = seen[k].0.min(l); seen[k].1 = seen[k].1.max(l); } } } } }
    for (q, n) in sum.iter_mut().zip(took) { *q = *q * (1. / n as F) } sum
}
fn see(atlas: &[F], m: &Moment, near: &glass::Deck, o: V, d: V, px: F, dice: &mut Dice, slow: F) -> V {
    let fog = |o: V, d: V, t: F| if slow > 0. { m.quay.fog(o, d, t) * slow } else { O };
    let (mut c, t) = m.quay.ground(o, d, dice, &|p, r, far| { let s = m.deck.look(atlas, p, r, 1e9, px * (1. + 0.4 * far.min(60.) * px)); s.light + fog(p, r, 1e9) });
    c = m.quay.haze(c, t); let s = near.look(atlas, o, d, t, px); c = c * 0.990f32.powf(s.sheets) + s.light + fog(o, d, t);
    if slow > 0. && s.sheets > 0. && t > s.first { // the nearest sheet mirrors what stands on this side of it
        let n = s.normal; let k = d.dot(n).abs(); let f = 0.04 + 0.96 * (1. - k).powi(5); let r = d - n * (2. * d.dot(n)); let p = o + d * s.first + r * 2e-3; let f = (2. * f / (1. + f)).min(0.7);
        if f > 0.02 { let far = if r.y < 0. { -p.y / r.y } else { 1e9 }; c += (m.deck.look(atlas, p, r, far, px * 2.).light + if r.y > 0. { m.quay.sky(r) * 0.6 } else { O } + m.quay.fog(p, r, far)) * (f * slow) } }
    c
}
/// Light spreads in the lens; then the eye's curve, grain and 8 bits
fn develop((hdr, split): (Vec<V>, F), w: usize, h: usize, seed: u32) -> Vec<u8> {
    let mut levels = vec![]; let (mut a, mut aw, mut ah) = (hdr.to_vec(), w, h);
    while aw.min(ah) > 12 && levels.len() < 7 { let (nw, nh) = (aw / 2, ah / 2); let mut n = vec![O; nw * nh]; for y in 0..nh { for x in 0..nw { n[y * nw + x] = (a[2 * y * aw + 2 * x] + a[2 * y * aw + 2 * x + 1] + a[(2 * y + 1) * aw + 2 * x] + a[(2 * y + 1) * aw + 2 * x + 1]) * 0.25; } } let n = blur(&blur(&n, nw, nh), nh, nw); levels.push((n.clone(), nw, nh)); (a, aw, ah) = (n, nw, nh); }
    let mut up = levels.pop().unwrap(); let g = [0.5, 0.62, 0.75, 0.85, 0.95, 1., 1.];
    while let Some((n, nw, nh)) = levels.pop() { let k = g[levels.len()]; let m = (0..nw * nh).map(|i| n[i] + tap(&up.0, up.1, up.2, ((i % nw) as F + 0.5) * 0.5 - 0.5, ((i / nw) as F + 0.5) * 0.5 - 0.5) * k).collect(); up = (m, nw, nh); }
    let mut o = Vec::with_capacity(w * h * 3); let mut dice = Dice::new(seed, 5);
    for y in 0..h { for x in 0..w { let b = tap(&up.0, up.1, up.2, (x as F + 0.5) * 0.5 - 0.5, (y as F + 0.5) * 0.5 - 0.5); let (u, z) = ((x as F / w as F - 0.5) * 2., (y as F / h as F - 0.5) * 2.); let dark = 1. - 0.16 * (u * u + z * z);
        let mut s = hdr[y * w + x]; if split > 2e-4 { let at = |k: F| tap(&hdr, w, h, w as F * (0.5 + 0.5 * u * k), h as F * (0.5 + 0.5 * z * k)); let q = split * (0.3 + u * u + z * z); s.x = at(1. + q * 2.).x; s.y = at(1. + q * 0.5).y; s.z = at(1. - q).z; } let c = (s * 0.90 + b * 0.040) * dark; let g = 0.008 * (dice.f() + dice.f() - 1.);
        // keeps the hue of a bright colour a little longer than each channel alone would
        let k = |q: F| { let q = q * 0.9; (q * (2.51 * q + 0.03)) / (q * (2.43 * q + 0.59) + 0.14) }; let l = c.max().max(1e-6); let all = c * (k(l) / l); let each = v(k(c.x), k(c.y), k(c.z)); let e = each.mix(all, 0.35);
        for q in [e.x, e.y, e.z] { let s = q.clamp(0., 1.).powf(1. / 2.2); o.push(((s + g * (1.2 - s)) * 255. + dice.f()).clamp(0., 255.) as u8) } } }
    o
}
fn blur(a: &[V], w: usize, h: usize) -> Vec<V> { let mut o = vec![O; w * h]; for y in 0..h { for x in 0..w { let g = |k: i32| a[y * w + (x as i32 + k).clamp(0, w as i32 - 1) as usize]; o[x * h + y] = g(0) * 0.375 + (g(-1) + g(1)) * 0.25 + (g(-2) + g(2)) * 0.0625; } } o }
fn tap(a: &[V], w: usize, h: usize, x: F, y: F) -> V { let (x, y) = (x.clamp(0., (w - 1) as F), y.clamp(0., (h - 1) as F)); let (i, j) = ((x as usize).min(w - 2), (y as usize).min(h - 2)); let (s, t) = (x - i as F, y - j as F); a[j * w + i].mix(a[j * w + i + 1], s).mix(a[(j + 1) * w + i].mix(a[(j + 1) * w + i + 1], s), t) }
fn main() {
    let a: Vec<String> = std::env::args().collect(); let n = |i: usize, d: F| a.get(i).map_or(d, |s| s.parse().unwrap()); let kit = film::Kit::read();
    let (w, h, spp) = (n(4, 540.) as usize, n(5, 540.) as usize, n(6, 8.) as usize); let began = std::time::Instant::now();
    if a[1] == "run" { // run FPS FIRST COUNT W H SPP: raw pictures to stdout
        let (fps, first, count, w, h, spp) = (n(2, 30.), n(3, 0.) as usize, n(4, 1.) as usize, n(5, 540.) as usize, n(6, 540.) as usize, n(7, 3.) as usize); let mut o = std::io::stdout().lock();
        for i in first..first + count { let t = i as F / fps; o.write_all(&develop(draw(&kit, t, w, h, spp, 0.5 / fps), w, h, i as u32)).unwrap() } return }
    if a[1] == "still" { let t = n(2, 0.); let p = develop(draw(&kit, t, w, h, spp, 1. / 120.), w, h, 1); let mut f = std::fs::File::create(&a[3]).unwrap(); write!(f, "P6\n{w} {h}\n255\n").unwrap(); f.write_all(&p).unwrap(); eprintln!("{:.2} s", began.elapsed().as_secs_f32()); }
}
