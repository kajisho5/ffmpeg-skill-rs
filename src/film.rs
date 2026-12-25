//! What happens when. One set of 120 sheets of glass, from the first picture to the last, never cut. `b` counts beats of 0.4 s.
use crate::{base::*, glass::*, place::*, solid::Place, Cam, Moment};
use std::{collections::HashMap, f32::consts::{PI, TAU}};
pub const N: usize = 120;
/// Eight jobs stand between the landing of the 5 and the race. The plan below was written without them: from the race on, the song is this much further
const MORE: F = 32.;
/// What was measured (benchmarks/speed.json, docs/own-time.md): how many times quicker, what, seconds of 4.40 and of 5.0
const JOB: [(&str, &str, F, F); 8] = [("1.1×", "measuring", 2.30, 2.12), ("1.4×", "size and length", 0.16, 0.12), ("1.6×", "one picture of it all", 4.04, 2.51), ("1.9×", "captions", 49.04, 25.19), ("2.3×", "vertical", 67.04, 28.58), ("2.4×", "30 s, to the frame", 24.54, 10.40), ("2.5×", "pauses cut", 38.19, 15.19), ("3.8×", "loudness", 15.64, 4.10)];
/// The beat at which this picture began: what is written does not blur
fn still(b: F) -> F { (b * 24. + 0.01).floor() / 24. }
fn job(q: usize) -> F { 40. + 4. * q as F }
/// The table: what, seconds before and now, digits, how many times quicker, the beat it comes (in the plan). The first nine are 4.40 against 5.0
const ROWS: [(&str, F, F, usize, &str, F); 13] = [("all four in one call", 83.26, 17.34, 1, "4.8×", 47.9), ("loudness", 15.64, 4.10, 1, "3.8×", 49.), ("pauses cut", 38.19, 15.19, 1, "2.5×", 49.5), ("30 s, to the frame", 24.54, 10.40, 1, "2.4×", 50.), ("vertical", 67.04, 28.58, 1, "2.3×", 50.5), ("captions", 49.04, 25.19, 1, "1.9×", 51.), ("one picture of it all", 4.04, 2.51, 1, "1.6×", 51.5), ("size and length", 0.16, 0.12, 2, "1.4×", 52.), ("measuring", 2.30, 2.12, 1, "1.1×", 52.5),
    ("one photo out of it", 13.0, 2.1, 1, "6.2×", 54.), ("title changed", 24.4, 6.1, 1, "4.0×", 55.), ("hearing 150 s of talk", 25.7, 15.9, 1, "1.6×", 56.), ("hearing 900 s of talk", 102.5, 69.4, 1, "1.5×", 57.)];
fn row_y(r: usize) -> F { if r == 0 { 8.16 } else if r < 9 { 7.46 - 0.56 * (r - 1) as F } else { 2.42 - 0.56 * (r - 9) as F } }
const FULL: usize = 1;
const DISC: usize = 2;
const SOMEBODY: usize = 3;
const EDGE: F = 62.;
const PALE: V = v(0.60, 0.85, 1.0);
fn green() -> V { hex(0x2CE683) }
fn hue(u: F) -> V { let u = u - u.floor(); let c = [hex(0x2CE683), hex(0x18c8ff), hex(0x5a3cff), hex(0xff2470), hex(0xff8a2c), hex(0x2CE683)]; let x = u * 5.; let i = (x as usize).min(4); c[i].mix(c[i + 1], x - i as F) }
fn rnd(i: usize, k: usize) -> F { hash(i as i32, k as i32, 99) }
fn snap(x: F) -> F { let x = 1. - x.clamp(0., 1.); 1. - x * x * x * x }
fn gone(b: F, at: F, long: F) -> F { if b < at { 0. } else { (-(b - at) / long).exp() } }

struct Key { b: F, p: [F; 7] }
pub struct Kit { pub words: Vec<Word>, pub atlas: Vec<F>, map: HashMap<(char, char), (usize, F)>, ear: Vec<[F; 5]>, voice: Vec<F>, tools: Vec<String>, keys: Vec<Key> }
#[derive(Clone, Copy, Default)]
pub struct Ear { sub: F, wob: F, mid: F, high: F, hit: F }
impl Kit {
    pub fn read() -> Kit {
        let mut words = vec![Word::read("d5"), Word::full(), Word::disc(), Word::person()]; let mut map = HashMap::new();
        for l in std::fs::read_to_string("tex/pens.txt").unwrap().lines() { let (a, b) = l.split_once(' ').unwrap(); let f = a.chars().next().unwrap(); let c = char::from_u32(a[1..].parse().unwrap()).unwrap(); let i = if c == ' ' { 0 } else { words.push(Word::read(a)); words.len() - 1 }; map.insert((f, c), (i, b.parse::<F>().unwrap())); }
        let fl = |p: &str| std::fs::read(p).unwrap().chunks_exact(4).map(|c| F::from_le_bytes(c.try_into().unwrap())).collect::<Vec<F>>();
        let ear = fl("song/ear.f32").chunks_exact(5).map(|c| c.try_into().unwrap()).collect();
        let tools = "audio background batch broll caption check color crop cropdetect cut deinterlace denoise export fit freeze graphics grid insert join look loop loudness metadata multicam overlay pad proxy redact render report reverse scenes sequence silence speedramp sphere stabilize straighten sync verify waveform".split(' ').map(String::from).collect();
        let atlas = atlas(&mut words); let mut k = Kit { words, atlas, map, ear, voice: fl("song/voice_env.f32"), tools, keys: vec![] }; k.keys = keys(); k
    }
    pub fn ear(&self, t: F) -> Ear { let x = (t * 60.).max(0.); let i = (x as usize).min(self.ear.len() - 2); let (a, b, f) = (self.ear[i], self.ear[i + 1], (x - i as F).min(1.)); let g = |k: usize| mix(a[k], b[k], f); Ear { sub: g(0), wob: g(1), mid: g(2), high: g(3), hit: g(4) } }
    fn said(&self, b: F) -> F { let x = ((b + MORE) * 24.).max(0.); let i = (x as usize).min(self.voice.len() - 2); mix(self.voice[i], self.voice[i + 1], (x - i as F).min(1.)) }
    fn wide(&self, s: &str, f: char) -> F { s.chars().map(|c| self.map.get(&(f, c)).map_or(0.3, |g| g.1) - 0.035).sum() }
}

/// Where a sheet is, and what is in it
#[derive(Clone, Copy)]
struct Pose { c: V, yaw: F, pitch: F, roll: F, w: F, h: F, rim: V, ink: V, word: usize, em: F, ox: F, oy: F, turn: F, fill: F, line: F }
const P: Pose = Pose { c: O, yaw: 0., pitch: 0., roll: 0., w: 1.6, h: 0.9, rim: O, ink: O, word: FULL, em: 1., ox: 0., oy: 0., turn: 0., fill: 0., line: 0.008 };
fn blend(a: &Pose, b: &Pose, k: F) -> Pose {
    if k <= 0. { return *a } if k >= 1. { return *b } let m = |x: F, y: F| mix(x, y, k); let (n, fade) = if a.word == b.word { (if k < 0.5 { a } else { b }, 1.) } else { (if k < 0.5 { a } else { b }, (1. - 2. * k).abs()) };
    Pose { c: a.c.mix(b.c, k), yaw: m(a.yaw, b.yaw), pitch: m(a.pitch, b.pitch), roll: m(a.roll, b.roll), w: m(a.w, b.w), h: m(a.h, b.h), rim: a.rim.mix(b.rim, k), ink: a.ink.mix(b.ink, k) * fade, word: n.word, em: n.em, ox: n.ox, oy: n.oy, turn: n.turn, fill: m(a.fill, b.fill), line: m(a.line, b.line) }
}
impl Pose { fn sheet(&self) -> Sheet { let m = Place::turned(self.c, self.yaw, self.pitch, self.roll).m; Sheet { c: self.c, x: m[0], y: m[1], w: self.w, h: self.h, rim: self.rim, ink: self.ink, ox: self.ox, oy: self.oy, turn: self.turn, em: self.em, fill: self.fill, line: self.line, word: self.word as u32 } } }

/// A flat place to write on: middle, right, up, and away from the reader
#[derive(Clone, Copy)]
struct Board { c: V, x: V, y: V, n: V }
struct Stage<'a> { kit: &'a Kit, all: Vec<Sheet>, signs: Vec<Sheet>, wires: Vec<Wire>, loose: Vec<Wire>, glow: Vec<Lamp> }
impl<'a> Stage<'a> {
    fn add(&mut self, p: &Pose) { if p.w > 0.004 && p.h > 0.004 && (p.rim.max() > 1e-4 || p.ink.max() > 1e-4) { self.all.push(p.sheet()) } }
    fn wire(&mut self, a: V, b: V, c: V, r: F, halo: F) { self.wires.push(Wire { a, b, c, r, halo }) }
    /// `side`: 0 starts at the board's middle, 0.5 is centred, 1 ends there. `deep`: more slices behind, and how far apart
    fn text(&mut self, s: &str, f: char, b: &Board, em: F, side: F, ink: V, fill: F, deep: (usize, F)) {
        let mut pen = -self.kit.wide(s, f) * em * side;
        for c in s.chars() { let Some(&(i, go)) = self.kit.map.get(&(f, c)) else { pen += 0.3 * em; continue }; if c != ' ' { let w = &self.kit.words[i]; let (gx, gy) = (w.x0 + w.wide * 0.5, w.y1 - w.h as F * w.u * 0.5);
                for k in 0..=deep.0 { let q = k as F / deep.0.max(1) as F; let ink = if k == 0 { ink } else { hue(0.02 + 0.55 * q) * (ink.max() * 0.42 * (1. - 0.75 * q)) };
                    self.signs.push(Sheet { c: b.c + b.x * (pen + gx * em) + b.y * (gy * em) + b.n * (k as F * deep.1), x: b.x, y: b.y, w: w.wide * 0.5 * em, h: w.h as F * w.u * 0.5 * em, rim: O, ink, ox: -gx * em, oy: -gy * em, turn: 0., em, fill: if k == 0 { fill } else { 0. }, line: 0.010 * em, word: i as u32 }) } }
            pen += (go - 0.035) * em; }
    }
    /// Sparks thrown from a place, `age` seconds ago
    fn burst(&mut self, seed: u32, n: usize, from: V, wide: V, way: V, speed: F, age: F, long: F, tint: V) {
        if age <= 0. || age > long { return } let mut d = Dice::new(seed, 5);
        for _ in 0..n { let mut w = d.ball() + way; w.y = w.y.abs() * 0.9; let sp = speed * (0.12 + d.f().powi(3)); let p0 = from + v(d.f() - 0.5, d.f() - 0.5, d.f() - 0.5) * wide; let hot = d.f(); let drag = (1. - (-age * 1.6).exp()) / 1.6;
            let p = p0 + w * (sp * drag) - v(0., 4.9 * age * age, 0.); let vel = w * (sp * (-age * 1.6).exp()) - v(0., 9.8 * age, 0.); let left = 1. - age / (long * (0.35 + 0.65 * d.f())); if p.y < 0.015 || left <= 0. { continue }
            self.loose.push(Wire { a: p, b: p - vel * 0.011, c: hex(0xffb14a).mix(ONE, hot * hot).mix(tint, if hot < 0.4 { 0.85 } else { 0. }) * ((1.0 + 5. * hot.powi(4)) * left.min(1.)), r: 0.0034, halo: 0.028 }) }
    }
    fn fan(&mut self, from: V, yaw: F, n: usize, open: F, lift: F, t: F, gain: F) {
        if gain <= 0.01 { return } for i in 0..n { let a = yaw + ((i as F + 0.5) / n as F - 0.5) * open; let up = lift * (0.35 + 0.65 * (i as F * 1.7 + t * 1.3).sin().abs()); self.wire(from, from + v(a.sin(), up, a.cos()).unit() * 90., [green(), hue(0.2), hue(0.6), hue(0.22)][i % 4] * gain, 0.010, 0.10) }
    }
}

// ---- the camera: place, direction, how wide, tilt
fn keys() -> Vec<Key> {
    let first: &[(F, V, V, F, F)] = &[
        (0., v(-1.15, 1.20, -0.55), v(0.15, 1.40, 2.6), 1.02, -0.16), (1.6, v(-2.2, 0.85, -1.2), v(0.30, 1.48, 3.4), 0.92, -0.08), (3., v(-2.55, 0.74, -1.6), v(0.28, 1.58, 4.0), 0.86, -0.04), (5., v(-2.35, 0.84, -1.6), v(0.22, 1.60, 4.4), 0.86, -0.03), (7.9, v(-1.5, 1.2, -1.9), v(0., 1.7, 6.), 0.82, 0.),
        (8.8, v(-1.1, 1.50, -2.7), v(0.1, 1.7, 6.), 0.94, 0.08), (15.8, v(1.2, 1.45, -1.3), v(-0.1, 1.75, 7.), 0.90, -0.08), (18., v(0.4, 1.40, -1.7), v(0., 1.66, 3.), 0.86, -0.03), (24., v(-0.5, 1.30, -1.5), v(0., 1.66, 3.), 0.84, 0.04), (27.2, v(0., 1.45, -1.35), v(0., 1.66, 3.), 0.82, 0.), (31.6, v(0., 1.55, -0.25), v(0., 1.66, 3.), 0.76, 0.),
        (32.25, v(-0.7, 0.9, -0.9), v(0., 1.66, 3.2), 0.96, -0.10), (33., v(-1.95, 0.42, 0.25), v(0.10, 1.66, 3.6), 0.80, -0.06), (33.9, v(-2.15, 0.46, 0.35), v(0.08, 1.64, 3.7), 0.79, -0.05), (34.3, v(2.3, 0.40, 0.10), v(-0.15, 1.75, 3.7), 0.84, 0.10), (35.8, v(2.7, 0.55, 0.30), v(-0.10, 1.70, 4.), 0.82, 0.06), (36.25, v(-0.25, 0.75, -0.75), v(0., 1.62, 4.), 0.80, 0.), (37.8, v(0.15, 0.95, -0.45), v(0., 1.62, 4.), 0.80, 0.02), (38.2, v(0.55, 1.05, -1.6), v(0.05, 1.60, 4.), 0.74, 0.), (39.5, v(0.62, 0.98, 2.1), v(0.25, 1.35, 8.), 1.10, 0.05)];
    let jobs: &[(F, V, V, F, F)] = &[(40.2, v(0.00, 1.25, -1.28), v(0., 2.60, 3.2), 0.92, 0.05), (43.7, v(0.35, 1.05, -0.73), v(0., 2.62, 3.2), 0.84, -0.01), (44.25, v(-2.70, 1.35, 0.02), v(0.15, 2.45, 3.6), 0.90, -0.07), (47.7, v(-2.20, 1.20, -0.08), v(0.2, 2.45, 3.6), 0.85, -0.03), (48.25, v(1.50, 1.70, -1.38), v(0., 2.70, 3.6), 0.90, 0.06), (51.7, v(0.80, 1.55, -1.08), v(0., 2.70, 3.6), 0.85, 0.02),
        (52.25, v(-1.90, 0.75, -0.58), v(0.1, 2.55, 3.4), 0.90, -0.08), (55.7, v(-1.40, 0.80, -0.68), v(0.1, 2.55, 3.4), 0.85, -0.04), (56.25, v(1.70, 1.00, -0.88), v(0., 2.60, 3.4), 0.90, 0.07), (59.7, v(1.10, 0.95, -0.98), v(0., 2.60, 3.4), 0.85, 0.03), (60.25, v(-2.40, 1.90, -0.78), v(0., 2.50, 3.6), 0.90, -0.06), (63.7, v(-1.70, 1.60, -0.88), v(0., 2.50, 3.6), 0.86, -0.02),
        (64.25, v(1.61, 0.60, -0.28), v(0.35, 2.55, 3.4), 0.92, 0.09), (67.7, v(1.30, 0.70, -0.48), v(0.35, 2.55, 3.4), 0.87, 0.05), (68.2, v(0.00, 0.90, -1.68), v(0., 2.65, 3.2), 0.94, 0.), (71.2, v(0.00, 0.95, -1.42), v(0., 2.80, 3.2), 0.90, 0.)];
    let late: &[(F, V, V, F, F)] = &[
        (40.1, v(0.1, 1.5, 1.2), v(0.3, 1.2, 8.), 0.98, 0.), (41.2, v(0.3, 1.45, 5.5), v(1.0, 0.95, 14.), 1.02, 0.03), (43.6, v(0.4, 1.45, 24.), v(1.4, 1.0, 34.), 1.0, 0.04), (44.4, v(0.7, 1.5, 29.6), v(1.8, 1.3, 36.), 0.86, 0.), (46., v(1.3, 1.5, 30.6), v(1.95, 1.4, 38.), 0.84, 0.), (46.85, v(1.36, 1.5, 30.85), v(1.97, 1.42, 38.), 0.84, 0.),
        (47.8, v(1.5, 2.6, 32.4), v(0.3, 5.0, 26.), 0.94, 0.05), (51., v(0.9, 3.5, 32.6), v(0.05, 4.7, 26.), 0.90, 0.02), (56., v(-0.5, 3.9, 32.5), v(0., 4.65, 26.), 0.88, -0.01), (59.8, v(-0.35, 4.1, 32.3), v(0., 4.65, 26.), 0.87, 0.), (60.3, v(-0.1, 4.2, 32.5), v(0., 4.62, 26.), 0.90, 0.02), (63.4, v(0.1, 4.25, 32.3), v(0., 4.60, 26.), 0.88, 0.), (66., v(5.4, 0.95, 29.4), v(2.6, 2.25, 24.), 0.88, -0.05), (74., v(-4.4, 1.0, 29.7), v(-2.3, 2.2, 24.), 0.90, 0.05), (76.6, v(-1.4, 1.0, 32.6), v(0., 2.4, 24.), 0.90, 0.02), (78., v(-1.0, 1.05, 32.5), v(0., 2.4, 24.), 0.88, 0.), (84., v(1.2, 1.2, 32.4), v(0., 2.45, 24.), 0.84, 0.), (90., v(0., 1.3, 31.4), v(0., 2.45, 24.), 0.82, 0.), (95.9, v(0., 1.7, 30.2), v(0., 1.75, 22.), 0.74, 0.),
        (96.4, v(0., 1.7, 29.), v(0., 1.7, 20.), 1.06, 0.12), (100., v(0.2, 1.65, 13.), v(0., 1.7, 0.), 1.10, -0.18), (103.4, v(0., 1.6, -2.4), v(0., 1.9, -12.), 1.02, 0.10), (104.6, v(3.2, 0.9, -4.9), v(0.2, 2.8, -14.), 0.88, 0.05), (111.4, v(-3.6, 0.8, -5.6), v(-0.2, 2.8, -14.), 0.88, -0.05),
        (113., v(-0.9, 1.0, -4.6), v(0., 2.9, -14.), 0.82, 0.), (115.9, v(-2.2, 0.85, -5.6), v(0., 2.8, -14.), 0.84, 0.03), (118.4, v(1.2, 0.70, -6.0), v(0.2, 2.9, -14.), 0.88, -0.05), (121., v(4.6, 0.95, -8.0), v(0.3, 2.9, -14.), 0.86, -0.03), (123.6, v(2.6, 1.05, -7.6), v(0., 2.8, -14.), 0.84, 0.), (125., v(-2.6, 0.9, -6.6), v(0., 2.6, -13.), 0.92, 0.08), (128., v(2.4, 0.7, -6.8), v(0., 2.4, -13.), 0.92, -0.08), (131.6, v(0.9, 3.4, -5.4), v(0., 2.2, -13.), 0.90, 0.06),
        (132.6, v(1.95, 0.42, -7.4), v(-0.1, 1.7, -10.8), 0.84, 0.06), (135.6, v(1.3, 0.55, -6.6), v(0., 1.75, -11.5), 0.82, 0.03), (136.5, v(0., 1.5, -4.6), v(0., 2.15, -11.), 0.80, 0.), (150., v(0., 1.6, -5.6), v(0., 2.15, -11.), 0.78, 0.)];
    let mut last = 0.; first.iter().chain(jobs).copied().chain(late.iter().map(|k| (k.0 + MORE, k.1, k.2, k.3, k.4))).map(|(b, o, to, wide, roll)| { let d = to - o; let mut yaw = d.x.atan2(d.z); while yaw - last > PI { yaw -= TAU } while yaw - last < -PI { yaw += TAU } last = yaw; Key { b, p: [o.x, o.y, o.z, yaw, (d.y / d.x.hypot(d.z)).atan(), wide, roll] } }).collect()
}
/// Strong moments: beat, how hard
const HITS: &[(F, F)] = &[(8., 1.4), (32., 3.2), (34., 0.7), (36., 1.4), (38., 0.7), (40., 1.6), (44., 1.5), (48., 1.6), (52., 1.6), (56., 1.7), (60., 1.8), (64., 1.8), (68., 2.4), (76., 2.0), (79.9, 1.6), (81., 0.5), (81.5, 0.5), (82., 0.5), (82.5, 0.5), (83., 0.5), (83.5, 0.5), (84., 0.5), (84.5, 0.5), (86., 1.), (87., 1.), (88., 1.), (89., 1.), (92., 3.0), (110., 1.2), (112., 1.2), (114., 1.2), (128., 3.2), (130., 0.8), (132., 1.2), (134., 0.8), (136., 1.6), (144., 1.6), (148., 2.4), (156., 1.8), (158., 0.8), (160., 1.8), (162., 0.8), (164., 2.6), (166., 0.8), (168., 3.0)];
fn camera(kit: &Kit, b: F, shake: bool) -> (V, F, F, F, F) {
    let k = &kit.keys; let i = k.iter().rposition(|q| q.b <= b).unwrap_or(0).min(k.len() - 2); let (p, q) = (&k[i], &k[i + 1]); let h = q.b - p.b; let x = ((b - p.b) / h).clamp(0., 1.); let mut o = [0f32; 7];
    for j in 0..7 { // smooth through every key, and never beyond it
        let s = (q.p[j] - p.p[j]) / h; let slope = |a: Option<F>, c: Option<F>| match (a, c) { (Some(a), Some(c)) if a * c > 0. => 2. * a * c / (a + c), _ => 0. };
        let l = (i > 0).then(|| (p.p[j] - k[i - 1].p[j]) / (p.b - k[i - 1].b)); let r = k.get(i + 2).map(|n| (n.p[j] - q.p[j]) / (n.b - q.b)); let (m0, m1) = (slope(l, Some(s)) * h, slope(Some(s), r) * h);
        let (x2, x3) = (x * x, x * x * x); o[j] = (2. * x3 - 3. * x2 + 1.) * p.p[j] + (x3 - 2. * x2 + x) * m0 + (3. * x2 - 2. * x3) * q.p[j] + (x3 - x2) * m1 }
    if shake { let a: F = HITS.iter().map(|&(at, s)| s * gone(b, at, 0.42)).sum::<F>() + COME.iter().map(|&at| 0.42 * gone(b, at, 0.30)).sum::<F>() + FALLS.iter().map(|&at| 0.5 * gone(b, at + MORE + 1.05, 0.3)).sum::<F>(); let n = |k: F| noise(b * 5.6 + k * 17., k) - 0.5; o[0] += n(1.) * 0.13 * a; o[1] = (o[1] + n(2.) * 0.10 * a).max(0.16); o[3] += n(3.) * 0.030 * a; o[4] += n(4.) * 0.034 * a; o[6] += n(5.) * 0.05 * a; o[5] *= 1. + 0.05 * a.min(2.); }
    (v(o[0], o[1], o[2]), o[3], o[4], o[5], o[6])
}
/// A board in front of where the camera is at beat `b`: `sx`, `sy` from -1 to 1 across the square picture
fn board(kit: &Kit, b: F, far: F, sx: F, sy: F) -> Board { let (o, yaw, pitch, wide, _) = camera(kit, b, false); let n = v(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()); let x = v(yaw.cos(), 0., -yaw.sin()); let y = n.cross(x); Board { c: o + (n + x * (sx * wide) + y * (sy * wide)) * far, x, y, n } }

// ---- the shapes the sheets take
fn tip(b: F) -> F { 2.2 + 58. * (b / 7.8).max(0.).powf(1.6) }
fn lane(b: F) -> (F, F) { ((b - 39.79) / 20.21, (b - 39.79) / 4.21) }
const COME: [F; 16] = [16., 17., 18., 19., 20., 21., 22., 23., 24., 24.5, 25., 25.5, 26., 26.25, 26.5, 27.];
/// Forty-one places on the picture, none on another (x and y from -1 to 1, z the depth)
fn spots41() -> &'static [V; 41] { static S: std::sync::OnceLock<[V; 41]> = std::sync::OnceLock::new(); S.get_or_init(|| { let mut o: Vec<V> = vec![]; let mut d = Dice::new(11, 4); let mut near = 0.42;
    while o.len() < 41 { let mut ok = false; for _ in 0..4000 { let p = v(d.f() * 2.2 - 1.1, d.f() * 1.62 - 0.52, 0.); if p.x.abs() < 0.62 && (p.y + 0.12).abs() < 0.17 { continue } if o.iter().all(|q| ((p.x - q.x) * 0.72).hypot((p.y - q.y) * 1.9) > near) { o.push(v(p.x, p.y, 1.4 + 9.5 * ((o.len() as F * 0.618_034 + 0.2).fract()))); ok = true; break } } if !ok { near *= 0.93 } }
    o.try_into().unwrap() }) }
fn comes(i: usize) -> F { let mut n = [1, 1, 1, 2, 2, 2, 3, 3, 3, 3, 3, 3, 4, 4, 3, 3].iter(); let (mut k, mut sum) = (0, 0); for c in n.by_ref() { sum += c; if i < sum { break } k += 1; } COME[k.min(15)] }
const SAID: (F, F) = (65.7, 75.5);
fn um(i: usize) -> Option<usize> { let b = SAID.0 + (SAID.1 - SAID.0) * i as F / (N - 1) as F; if b < 67.35 { Some(0) } else if b < 68.7 { Some(1) } else if (71.62..72.72).contains(&b) { Some(2) } else { None } }
const FALLS: [F; 3] = [78., 80., 82.];
fn five(u: F, z: F, em: F, w: &Word, near: F, th: F) -> Pose { let ink = green().mix(hex(0x18c8ff), ease(0.02, 0.30, u)).mix(hex(0x5a3cff), ease(0.30, 0.62, u)).mix(hex(0xff2470), ease(0.62, 0.95, u)); let (sn, cs) = (-th).sin_cos(); let (a, c) = (-(w.x0 + w.wide * 0.5) * em, -0.36 * em);
    Pose { roll: th, w: 2.5, h: 1.41, rim: PALE * (0.05 + 0.35 * near) + ink * 0.12, ink: (ink + ONE * (0.35 * near)) * (0.85 / (1. + z * 0.16) + 3.4 * near), word: 0, em, ox: a * cs + c * sn, oy: c * cs - a * sn, turn: -th, fill: 0.008 + 0.03 * near, line: 0.0065 + 0.010 * near, ..P } }
fn form(id: usize, i: usize, b: F, kit: &Kit, e: &Ear) -> Pose {
    let u = i as F / (N - 1) as F; let odd = i % 2 == 1; let j = i / 2;
    match id {
        0 => { // a video: 120 frames of a bouncing ball, lit one after another by the line of time
            let z = i as F * 0.42 + 1.; let tip = tip(b); let lit = ((tip - z) / 0.8).clamp(0., 1.); let fl = if tip > z { (-(tip - z) / 2.2).exp() } else { 0. }; let a = i as F * 0.145;
            Pose { c: v(0., 1.42, z), w: 2.0, h: 1.125, rim: PALE * (0.010 + 0.10 * lit + 1.5 * fl), ink: hue(0.55 * u + 0.02) * (1.5 * lit + 3. * fl), word: DISC, em: 0.52, ox: 1.35 * (a * 0.9).sin(), oy: -0.80 + 1.45 * (a * 1.3).sin().abs(), fill: 0.10, line: 0.010, ..P } }
        1 | 2 => { // forty-one tools in the air; then, hit by hit, one
            let age = b - 8.; let a = i as F * 2.399_96;
            let mut p = if i < 41 { let spot = spots41()[i]; let z = spot.z; let far = z + 1.9; let c = v(spot.x * far * 0.90, (1.55 + spot.y * far * 0.90).max(0.42), z); Pose { c: c + v(a.cos(), 0.4 * a.sin(), 0.) * (0.06 * age), yaw: (rnd(i, 2) - 0.5) * 0.9 + 0.05 * age * (rnd(i, 7) - 0.5), pitch: (rnd(i, 3) - 0.5) * 0.5, roll: (rnd(i, 4) - 0.5) * 0.6 + 0.05 * age * (rnd(i, 8) - 0.5), w: 0.70 + 0.022 * z, h: 0.30 + 0.010 * z, rim: PALE * 0.55 + hue(rnd(i, 5)) * 0.35, ink: hue(rnd(i, 5)) * 0.10, fill: 0.5, ..P } }
                else { let r = 0.9 + 5.2 * rnd(i, 1); let z = 0.2 + 12. * rnd(i, 6); Pose { c: v(r * a.cos(), (1.7 + r * 0.6 * a.sin()).max(0.1), z), yaw: rnd(i, 2) * 6. + 0.2 * age, pitch: rnd(i, 3) * 6. + 0.15 * age, roll: rnd(i, 4) * 6., w: 0.05 + 0.13 * rnd(i, 9), h: 0.04 + 0.10 * rnd(i, 10), rim: PALE * 0.35, ink: hue(rnd(i, 5)) * 0.35, fill: 0.5, ..P } };
            if id == 2 { let at = if i < 41 { comes(i) } else { COME[(i * 7) % 16] }; let k = ((b - at + 1.5) / 1.5).clamp(0., 1.); let k = k * k * k; let ring: F = COME.iter().map(|&c| gone(b, c, 0.28)).sum(); let quiet = ease(31.9, 31.0, b);
                let one = Pose { c: v(0., 1.66, 3.), w: 2.5, h: 1.41, rim: if i == 0 { PALE * (0.45 + (0.55 * ring).min(1.1) * quiet) } else { O }, ink: if i == 0 { green() * (0.05 * ring.min(2.) * quiet) } else { O }, fill: if i == 0 { 0.6 } else { 0. }, ..P }; p = blend(&p, &one, k); if i >= 41 && k > 0.98 { p.w = 0. } }
            p }
        3 | 11 => { let (t0, flip) = if id == 3 { (32., 1.) } else { (132., -1.) }; let open = snap((b - t0) / 0.55); let z = u * 15. * open; let near = (-z * 2.2).exp() * if open < 0.3 && i > 0 { 0. } else { 1. }; let th = (0.9 * u * u + (0.55 * e.wob - 0.15) * u + 0.10 * ((b - t0) * PI * 0.5).sin() * u) * open; let mut p = five(u, z, 3.45, &kit.words[0], near, th * flip);
            p.c = if id == 3 { v(0., 1.66, 3. + z) } else { p.yaw = PI; v(0., 1.75, -11. - z) }; p.ink = p.ink * (0.75 + 0.5 * e.mid); p.rim = p.rim * (0.8 + 1.0 * e.high); p }
        4 => { // the race: every sheet a piece of the same job
            let (p4, p5) = lane(b); let z = 3. + j as F * 0.5; let (x, p, c, base) = if odd { (1.9, p5, green(), 0.075) } else { (-1.9, p4, v(0.95, 0.97, 1.0), 0.05) }; let q = p * 60. - j as F; let lit = q.clamp(0., 1.); let fl = if q > 0. { (-q / if odd { 5. } else { 1.6 }).exp() } else { 0. }; let done = if odd { gone(b, 44., 1.0) } else { 0. };
            Pose { c: v(x, 0.92, z), w: 1.2, h: 0.68, rim: PALE * (0.09 + 0.05 * lit) + c * (0.32 * lit + 0.9 * fl + 0.8 * done), ink: c * (base * lit + if odd { 0.62 } else { 0.40 } * fl + 0.16 * done), fill: 0.34, ..P } }
        5 => { // the table: thirteen lines of nine tiles, each turning over when its line comes
            if i >= 117 { return Pose { c: v(0., 4.58, 25.99), yaw: PI, w: if i == 117 { 4.98 } else { 0. }, h: 4.42, rim: PALE * 0.30 + green() * (1.6 * gone(b, 60., 0.8)), ..P } }
            let (r, col) = (i / 9, i % 9); let at = ROWS[r].5; let k = snap((b - at + 0.10 - col as F * 0.03) / 0.45); let fl = gone(b, at, 0.5) + if r == 0 { 1.4 * gone(b, 60., 0.6) } else { 0. };
            Pose { c: v(4.24 - col as F * 1.06, row_y(r), 26.), yaw: PI, pitch: PI * 0.5 * (1. - k), w: 0.515, h: if r == 0 { 0.37 } else { 0.255 }, rim: PALE * (0.10 + 0.10 * k) + green() * (0.9 * fl), ink: hex(0x2f7fd0) * (0.020 + 0.05 * fl), fill: 1., ..P } }
        20..=27 => work(id - 20, i, b, kit, e),
        6 => { // the frames stand like a voice; the ums fall out and the rest close ranks
            let t = SAID.0 + (SAID.1 - SAID.0) * u; let gap = 0.112; let who = um(i); let mut x = 6.66 - i as F * gap; let mut fill = 0.75; let mut c = v(0., 1.86, 24.); let (mut pitch, mut roll) = (0., 0.); let loud = kit.said(t).max(kit.said(t + 0.05)); let mut h = 0.08 + 1.62 * loud.powf(0.75); let lit = ((b - t) / 0.12).clamp(0., 1.); let mut ink = ONE.mix(hue(0.2), 0.45) * (0.10 + 0.75 * lit + 2.2 * gone(b, t, 0.35));
            for (g, &at) in FALLS.iter().enumerate() { let n = (0..N).filter(|&q| um(q) == Some(g)).count() as F * gap; let k = snap((b - at - 1.) / 0.30); let first = (0..N).position(|q| um(q) == Some(g)).unwrap(); if i > first { x += n * k } x -= n * k * 0.5; }
            if let Some(g) = who { ink = hex(0xff7a1c) * (0.12 + 1.1 * lit + 2.5 * gone(b, t, 0.35) + 0.9 * ease(FALLS[g] - 1., FALLS[g], b)); let age = (b - FALLS[g]) * 0.4; if age > 0. { c.y -= 6.5 * age * age; pitch = 3. * age * (1. + rnd(i, 3)); roll = 2.5 * age * (rnd(i, 4) - 0.5) * 2.; c.z += 1.6 * age * rnd(i, 5); if c.y < 0.15 { fill = 0.; h = 0.; } } }
            else if b > 84. { let r = (0..i).filter(|&q| um(q).is_none()).count() as F; let m = (0..N).filter(|&q| um(q).is_none()).count() as F; let at = 86. + 4.6 * r / m; ink = ONE.mix(green(), 0.75) * (0.55 + 2.6 * gone(b, at, 0.4)); if b > 91. { h *= 0.55 + 1.1 * kit.said(b) + 0.2 * ((b * 9. + r * 0.2).sin()) * ease(91., 95., b); ink = ink * (0.7 + 1.6 * kit.said(b)); } }
            Pose { c: v(x, c.y, c.z), yaw: PI, pitch, roll, w: 0.043, h, ink, fill, ..P } }
        7 => { let z = 31. - i as F * 0.34; Pose { c: v(0., 1.75, z), yaw: PI, roll: 1.1 * (u * 7. + b * 0.35).sin() + 0.5 * (e.wob - 0.4), w: 2.35, h: 1.35, rim: hue(u * 2.5 - b * 0.25) * (0.55 + 1.1 * e.mid) + PALE * (1.2 * e.hit), ..P } }
        8 => { if i < 72 { let (col, row) = (i % 12, i / 12); let at = 105. + (i as F / 72. * 18.).floor() * 0.25; let k = snap((b - at) / 0.4); let fl = gone(b, at, 0.35); Pose { c: v(5.225 - col as F * 0.95, 0.62 + row as F * 0.60, -14.), yaw: PI * k, w: 0.42, h: 0.25, rim: PALE * (0.22 * (1. - k)) + green() * (0.5 * k + 1.5 * fl), ink: PALE.mix(green(), k) * (0.10 + 0.55 * k + 2.4 * fl), fill: 0.5, ..P } }
            else { let q = (i - 72) as F / 47.; let a = q * PI; Pose { c: v(7.4 * a.cos(), 0.3 + 6.6 * a.sin(), -16.5), yaw: PI, roll: -a + PI * 0.5, w: 0.62, h: 0.34, rim: hue(q - b * 0.12) * (0.35 + 0.9 * e.mid), ..P } } }
        9 => { let z = -9. - i as F * 0.5; let g = 1. + 0.012 * i as F; Pose { c: v(0., 2.9, z), yaw: PI, roll: 0.05 * i as F * ((b - 112.) * 0.10).min(1.) + 0.3 * u * e.wob, w: 7.2 * g, h: 4.6 * g, rim: hue(0.55 + u * 0.8 - b * 0.10) * (0.10 + 0.55 * e.mid * (1. - u)), ..P } }
        10 => { // a ring of frames, twisted as it goes round
            let a = u * TAU * if b < 128. { 1.8 } else { 1. } + (b - 124.) * 0.32; let ring = snap((b - 128.) / 0.8); let r = mix(2.3, 3.1, ring); let y = mix(0.35 + 4.4 * u, 1.9 + 0.35 * (a * 2.).sin(), ring);
            Pose { c: v(r * a.cos(), y, -13. + r * a.sin()), yaw: -a, roll: mix(0.35, a * 1.5 + b * 0.4, ring) + 0.6 * (e.wob - 0.3), w: mix(0.95, 1.05, ring), h: mix(0.40, 0.62, ring), rim: hue(u * 1.5 + b * 0.1) * (0.35 + 1.2 * e.mid), ink: hue(u * 1.5 + b * 0.1 + 0.1) * (0.10 + 0.35 * e.wob), fill: 0.25, ..P } }
        _ => { // the mark: two panes and the line
            let left = !odd; let d = j as F; let pulse = gone(b, 136., 1.2); let c = v(if left { 0.52 } else { -0.52 }, 3.05, -11. - d * 0.010); let near = if j == 0 { 1. } else { 0.035 };
            if left { Pose { c, yaw: PI, w: 0.44, h: 0.80, rim: PALE.mix(ONE, 0.6) * (near * (1.6 + 2. * pulse)), ..P } } else { Pose { c, yaw: PI, w: 0.44, h: 0.80, rim: ONE * (near * 0.8), ink: ONE * (if j == 0 { 1.15 + 2. * pulse } else { 0. }), fill: 1., ..P } } }
    }
}
/// The eight jobs, done by the frames themselves
fn work(q: usize, i: usize, b: F, kit: &Kit, e: &Ear) -> Pose {
    let a = b - job(q); let s = (i as F + 0.5) / N as F; let _ = kit;
    match q {
        0 => { // measured: two rings of scales, a needle in each
            let (n, j, rad, z) = if i < 80 { (80, i, 2.15, 4.2) } else { (40, i - 80, 1.42, 4.0) }; let u = (j as F + 0.5) / n as F; let th = (u - 0.5) * 3.5; let at = needle(a, (i >= 80) as usize, e); let near = (-((u - at) * 26.).powi(2)).exp(); let c = if u < 0.62 { green() } else if u < 0.84 { hex(0xffc42a) } else { hex(0xff3a2a) };
            Pose { c: v(rad * th.sin(), 0.55 + rad * th.cos(), z), roll: -th, w: if i < 80 { 0.026 } else { 0.034 }, h: if j % 10 == 0 { 0.25 } else { 0.16 }, ink: c * (if u < at { 1.1 } else { 0.10 } + 2.4 * near), fill: 0.95, ..P } }
        1 => { // size and length: the film as a block, its length drawn out
            let open = snap((a - 0.5) / 0.9); let end = i == 0 || i == N - 1; let run = ((a - 1.6) / 1.8).fract(); let lit = if a > 1.6 { (-((s - run) * 14.).powi(2)).exp() } else { 0. }; let w = i as F * 0.145;
            Pose { c: v(0.45, 0.98, 3.0 + i as F * mix(0.004, 0.050, open)), w: 1.42, h: 0.80, rim: PALE * (if end { 1.4 } else { 0.05 } + 0.9 * lit), ink: hue(0.55 * s + 0.02) * (0.55 + 2.5 * lit), word: DISC, em: 0.38, ox: 0.98 * (w * 0.9).sin(), oy: -0.55 + 1.02 * (w * 1.3).sin().abs(), fill: 0.10, line: 0.009, ..P } }
        2 => { // one picture of its moments
            let (col, row) = ((i % 15) as F - 7., (i / 15) as F); let w = i as F * 0.145; let lit = gone(b, job(2) + 0.35 + 1.7 * s, 0.35);
            Pose { c: v(col * 0.462, 2.16 - row * 0.268, 4.3 - 0.022 * col * col), yaw: 0.095 * col, w: 0.222, h: 0.125, rim: PALE * 0.42 + ONE * (1.6 * lit), ink: hue(0.55 * s + 0.02) * (0.9 + 2.2 * lit), word: DISC, em: 0.105, ox: 0.150 * (w * 0.9).sin(), oy: -0.070 + 0.130 * (w * 1.3).sin().abs(), fill: 0.75, line: 0.006, ..P } }
        3 | 4 => { // words run through the frames; then every frame turns upright and keeps the speaker
            let key = if i % 8 == 0 { 1. } else { 0. }; let k = if q == 3 { 0. } else { snap((a - 0.8 - s * 1.5) / 0.45) }; let w = i as F * 0.055; let (ox, oy) = (0.74 * (0.5 + 0.5 * w.sin()) - 0.37, -0.02 + 0.05 * (w * 2.3).sin()); let fl = if k > 0. { gone(b, job(4) + 0.8 + s * 1.5, 0.35) } else { 0. };
            Pose { c: v(-0.30 + ox * k * 0.9 + 1.5 * s, 1.02 + 0.06 * k, 3.1 + i as F * 0.055), w: mix(1.45, 0.52, k), h: mix(0.815, 0.925, k), rim: PALE * (0.02 + key * (0.30 + 0.5 * (-s * 9.).exp())) + green() * (0.7 * fl + (0.02 + 0.45 * key) * k), ink: hue(0.02 + 0.5 * s) * (key * (0.40 + 1.5 * (-s * 14.).exp() + 1.4 * fl)), word: SOMEBODY, em: mix(1.02, 1.10, k), ox: ox * (1. - k), oy, fill: if i == 0 { 0.42 } else { 0.02 * key }, line: 0.012, ..P } }
        5 => { // 65 seconds in a row; two blades; the 30 between them step out
            let sec = 65. * s; let mid = (10. ..40.).contains(&sec); let out = snap((a - 1.75) / 0.35); let way = if sec < 10. { -1. } else { 1. }; let hit = gone(b, job(5) + 0.6, 0.3) * (-((sec - 10.) * 0.35).powi(2)).exp() + gone(b, job(5) + 1.2, 0.3) * (-((sec - 40.) * 0.35).powi(2)).exp();
            let c = v(-3.35 + 6.7 * s, 0.78, 3.9 + 0.9 * s) + if mid { v(-0.12, 0.62, -0.55) * out } else { v(way * 0.45, -0.10, 0.25) * out }; let dim = if mid { 1. } else { 1. - 0.75 * out };
            Pose { c, yaw: -0.95, w: 0.62, h: 0.35, rim: (PALE * 0.13 + ONE * (2. * hit)) * dim + if mid { green() * (0.24 * out + 1.6 * gone(b, job(5) + 1.75, 0.5)) } else { O }, ink: hue(0.55 * s + 0.02).mix(green(), if mid { out } else { 0. }) * (0.09 * dim), fill: 0.5, ..P } }
        6 => { // the pauses: five gaps, closed one after the other
            let wave = |j: F| 0.20 + 0.62 * ((j * 0.45).sin() * (j * 0.155).sin()).abs(); let g = i / 20; let gap = |q: usize| 0.34 * snap(a / 0.2) * (1. - snap((a - 1.2 - q as F * 0.4) / 0.22)); let open: F = (1..=g).map(gap).sum(); let all: F = (1..6).map(gap).sum(); let shut: F = (1..6).map(|q| gone(b, job(6) + 1.3 + q as F * 0.4, 0.25)).sum::<F>().min(1.6);
            Pose { c: v((i as F - 59.5) * 0.050 + open - all * 0.5, 1.0, 3.4), w: 0.017, h: wave(i as F), ink: green() * (0.9 + 1.5 * shut), fill: 0.85, ..P } }
        _ => { // the loudness: too loud and too quiet, until the line has passed
            let j = i as F * 0.5; let raw = 0.10 + 1.0 * ((j * 0.37).sin() * (j * 0.113 + 1.2).sin()).abs().powf(0.8); let when = 1.1 + s * 1.1; let k = snap((a - when) / 0.35); let h = mix(raw, 0.56, k); let hot = ease(0.62, 0.95, h);
            Pose { c: v((i as F - 59.5) * 0.055, 1.0, 3.4), w: 0.020, h, ink: green().mix(hex(0xff4a2c), hot) * (0.8 + 1.8 * if a > when { gone(a, when, 0.35) } else { 0. }), fill: 0.85, ..P } }
    }
}
fn needle(a: F, q: usize, e: &Ear) -> F { let x = (a - 0.25 - 0.2 * q as F).max(0.); let to = [0.74, 0.52][q]; (to * (1. - (-x * 2.6).exp() * (x * 5.2).cos()) + 0.05 * (e.sub - 0.5) * ease(0.5, 1.5, x)).clamp(0., 1.) }
/// (shape, first beat, beats one sheet takes, beats between the first sheet and the last)
const PLAN: &[(usize, F, F, F)] = &[(1, 8., 0.8, 0.), (2, 14.4, 0., 0.), (3, 32., 0., 0.), (20, 39.7, 0.6, 0.25), (21, 43.75, 0.5, 0.25), (22, 47.75, 0.5, 0.35), (23, 51.75, 0.5, 0.25), (24, 55.9, 0.3, 0.), (25, 59.75, 0.5, 0.25), (26, 63.75, 0.5, 0.25), (27, 67.8, 0.35, 0.), (4, 71.6, 0.7, 0.), (5, 79.2, 0.6, 0.35), (6, 95.6, 1.0, 0.7), (7, 127.9, 0.35, 0.), (8, 135.6, 0.8, 0.5), (9, 143.8, 0.8, 0.), (10, 155.7, 0.6, 0.2), (11, 163.8, 0.45, 0.), (12, 167.9, 0.5, 0.)];
/// What beat a shape believes it is
fn clock(id: usize, b: F) -> F { if (4..20).contains(&id) { b - MORE } else { b } }
fn pose(i: usize, b: F, kit: &Kit, e: &Ear) -> Pose {
    let u = i as F / (N - 1) as F; let j = PLAN.iter().rposition(|p| b >= p.1 + p.2 + p.3); let mut p = { let id = j.map_or(0, |j| PLAN[j].0); form(id, i, clock(id, b), kit, e) };
    for q in &PLAN[j.map_or(0, |j| j + 1)..] { if b <= q.1 { break } p = blend(&p, &form(q.0, i, clock(q.0, b), kit, e), snap((b - q.1 - u * q.3) / q.2.max(1e-3))); } p
}

/// One of the eight: how many times quicker, what it is, and both runs as light, at the same speed
fn number(s: &mut Stage, b: F) {
    let g = green(); let kit = s.kit;
    for (q, &(num, what, four, five)) in JOB.iter().enumerate() { let at = job(q); if b <= at - 0.02 || b >= at + 4.1 { continue }
        let (age, k) = (b - at, ease(at + 4.05, at + 3.8, b)); let slam = 1. - snap(age / 0.35); let when = at + 1.8; let far = 4.4; let unit = far * camera(kit, when, false).3; let em = 1.58 + 0.07 * q as F;
        s.text(num, 'b', &board(kit, when, far - 2.6 * slam, 0., 0.485), em, 0.5, (ONE * 0.55 + g * 1.6) * (k * (1. + 1.5 * gone(b, at, 0.4))), 0.25, (12, 0.085)); s.text(what, 'l', &board(kit, when, far, 0., 0.325), 0.50, 0.5, ONE * (1.35 * k * ease(at + 0.1, at + 0.35, b)), 0.95, (0, 0.));
        let run = ((still(b) - at - 0.3) / 2.1).clamp(0., 1.) * four; let on = k * ease(at + 0.15, at + 0.35, b); let d = if four < 1. { 2 } else { 1 };
        for (name, sec, y, c) in [("4.40", four, 0.205, ONE * 0.75), ("5.0", five, 0.105, g * 1.35)] { let l = board(kit, when, far, -0.60, y); let long = 1.06 * unit * run.min(sec) / four; let end = gone(run.max(sec) - sec + if run >= sec { 0. } else { 1e9 }, 0., four * 0.12);
            s.text(name, 'b', &Board { c: l.c - l.x * (0.05 * unit) - l.y * 0.075, ..l }, 0.25, 1., c * (1.3 * on), 0.95, (0, 0.)); if long > 0.004 { s.wire(l.c, l.c + l.x * long, c * ((2.6 + 4. * end) * on), 0.018, 0.075); s.wire(l.c + l.x * long, l.c + l.x * (long + 0.002), c * ((7. + 12. * end) * on), 0.030, 0.10) }
            s.text(&format!("{:.*} s", d, run.min(sec)), 'b', &Board { c: l.c + l.x * (long + 0.05 * unit) - l.y * 0.075, ..l }, 0.27, 0., c * ((1.4 + 1.6 * end) * on), 0.95, (0, 0.)) }
        s.burst(at as u32, 420, v(0., 2.9, 2.6), v(3.4, 0.9, 0.6), v(0., 0., -0.5), 8., age * 0.4, 0.9, g); s.fan(v(0., 0.3, 26.), PI, 12, 2.3, 0.45, b * 0.8 + q as F, k * (0.18 + 0.10 * q as F)) }
    let line = |s: &mut Stage, a: V, z: V, k: F, c: V| s.wire(a, z, c * k, 0.011, 0.075);
    let a = b - job(0); if (0. ..4.1).contains(&a) { let k = ease(4.0, 3.8, a) * ease(0., 0.3, a); let e = kit.ear(b * 0.4); for (q, rad, z) in [(0, 2.0, 4.15), (1, 1.28, 3.95)] { let th = (needle(a, q, &e) - 0.5) * 3.5; let c = v(0., 0.55, z); line(s, c, c + v(th.sin(), th.cos(), 0.) * rad, k * 5., if q == 0 { ONE } else { g }); } s.glow.push(Lamp { p: v(0., 0.6, 4.), c: g * (2. * k) }) }
    let a = b - job(1); if (0. ..4.1).contains(&a) { let k = ease(4.0, 3.8, a); let open = snap((a - 0.5) / 0.9); let long = 119. * mix(0.004, 0.050, open); let (x0, x1, y0, y1, z0) = (-0.97 - 0.10, 1.87, 0.18, 1.78, 2.97); let c = g * 4.5;
        let w = snap((a - 0.15) / 0.4); let h = snap((a - 0.35) / 0.4); line(s, v(x0 + 0.1, y0 - 0.09, z0), v(mix(x0 + 0.1, x1, w), y0 - 0.09, z0), k, c); line(s, v(x1 + 0.09, y0, z0), v(x1 + 0.09, mix(y0, y1, h), z0), k, c); line(s, v(x0, y0 - 0.09, z0 + 0.1), v(x0, y0 - 0.09, z0 + 0.1 + long), k * ease(0.5, 0.7, a), c);
        let face = Board { c: v(0.45, 0.24, 2.994), x: v(1., 0., 0.), y: UP, n: v(0., 0., 1.) }; let on = |f: F| ONE * (1.4 * k * ease(f, f + 0.2, a)); s.text("1920", 'b', &face, 0.27, 0.5, on(0.35), 0.95, (0, 0.)); s.text("1080", 'b', &Board { c: v(x1 + 0.20, 0.90, 2.994), ..face }, 0.27, 0., on(0.6), 0.95, (0, 0.)); s.text(&format!("{:.0} s", 65. * snap((still(b) - job(1) - 0.5) / 0.9)), 'b', &Board { c: v(x0 - 0.16, 0.24, z0 + 0.1 + long * 0.30), ..face }, 0.44, 1., on(0.8), 0.95, (0, 0.)) }
    let a = b - job(3); if (0.4..4.0).contains(&a) { let ws = [("every", 0.5), ("word", 1.2), ("on", 1.9), ("time", 2.4)]; let q = Board { c: v(-0.30, 0.36, 2.9), x: v(1., 0., 0.), y: UP, n: v(0., 0., 1.) }; let em = 0.42; let all: F = ws.iter().map(|w| kit.wide(w.0, 'b') + 0.22).sum::<F>() - 0.22; let mut pen = -all * em * 0.5; for (i, (w, at)) in ws.iter().enumerate() { let on = a >= *at && ws.get(i + 1).map_or(true, |n| a < n.1); s.text(w, 'b', &Board { c: q.c + q.x * pen, ..q }, em, 0., (if on { hex(0xffd21f) * 1.8 } else { ONE * 1.1 }) * ease(0.4, 0.55, a) * ease(4.0, 3.8, a), 0.95, (0, 0.)); pen += (kit.wide(w, 'b') + 0.22) * em } }
    let a = b - job(5); if (0.3..4.05).contains(&a) { let k = ease(4.0, 3.75, a); for (at, sec) in [(0.6, 10.), (1.2, 40.)] { let u = sec / 65.; let p = v(-3.35 + 6.7 * u, 0., 3.9 + 0.9 * u) + v(if sec < 20. { -0.10 } else { 0.10 }, 0., 0.) * snap((a - 1.75) / 0.35); let y = mix(9., 0.06, snap((a - at + 0.3) / 0.3)); s.wire(p + v(0., y, 0.), p + v(0., y + 2.0, 0.), (g * 5. + ONE) * k, 0.012, 0.10);
            s.text(&format!("{sec:.0} s"), 'b', &Board { c: p + v(0., 2.12, -0.05), x: v(1., 0., 0.), y: UP, n: v(0., 0., 1.) }, 0.34, 0.5, g * (1.5 * k * ease(at, at + 0.2, a)), 0.95, (0, 0.)); s.burst(60 + sec as u32, 260, p + v(0., 0.6, 0.), v(0.1, 1., 0.5), O, 6., (a - at) * 0.4, 0.6, g) } }
    let a = b - job(6); if (0. ..4.).contains(&a) { for q in 1..6 { let x = (q as F * 20. - 60.) * 0.050; s.burst(640 + q as u32, 150, v(x, 1., 3.4), v(0.1, 1.2, 0.1), O, 5., (a - 1.3 - q as F * 0.4) * 0.4, 0.5, g) } }
    let a = b - job(7); if (0.9..2.6).contains(&a) { let x = (((a - 1.1) / 1.1).clamp(0., 1.) * 120. - 60.) * 0.055; let k = ease(0.9, 1.1, a) * ease(2.6, 2.3, a); s.wire(v(x, 0.05, 3.38), v(x, 2.35, 3.38), (g * 5. + ONE) * k, 0.012, 0.11); s.glow.push(Lamp { p: v(x, 1., 3.3), c: g * (3. * k) }) }
}
/// Everything that was measured, on one wall. The first line is the race, still running
fn table(s: &mut Stage, b: F) {
    let g = green(); let (p4, _) = lane(still(b)); let back = 1. - 0.72 * ease(59.95, 60.05, b) * ease(62.1, 61.5, b); let out = ease(63.95, 63.4, b) * back; let on = |x: F, y: F, near: F| Board { c: v(-x, y, 26.012 + near), x: v(-1., 0., 0.), y: UP, n: v(0., 0., -1.) };
    for (t, y, at) in [("the same job, 4.40 → 5.0", 8.70, 47.9), ("inside 5.0, before → now", 2.86, 53.3)] { let k = ease(at, at + 0.4, b) * out; if k > 0. { s.text(t, 'l', &on(-4.66, y, 0.), 0.33, 0., PALE.mix(ONE, 0.4) * k, 0.95, (0, 0.)) } }
    for (r, &(what, four, five, d, times, at)) in ROWS.iter().enumerate() { let k = ease(at, at + 0.25, b) * out; if k <= 0. { continue } let y = row_y(r); let big = if r == 0 { 1.22 } else { 1. }; let low = y - 0.105 * big; let hit = gone(b, at, 0.5); let em = 0.37 * big;
        let p = if r == 0 { p4.clamp(0., 1.) } else { ((b - at) / 1.2).clamp(0., 1.) }; let won = if r == 0 { b >= 60. } else { true };
        s.text(what, 'l', &on(-4.62, low, 0.), em, 0., ONE * (1.25 * k * (1. + hit)), 0.95, (0, 0.)); s.text(&format!("{:.*} s", d, if r == 0 { four * p } else { four }), 'l', &on(1.16, low, 0.), em, 1., ONE * ((if won { 0.75 } else { 1.3 }) * k), 0.95, (0, 0.)); s.text("→", 'l', &on(1.30, low, 0.), em * 0.9, 0., PALE * (0.7 * k), 0.95, (0, 0.)); s.text(&format!("{:.*} s", d, five), 'b', &on(3.10, low, 0.), em, 1., (g * 1.15 + ONE * 0.15) * (k * (1. + hit)), 0.95, (0, 0.));
        let since = if r == 0 { b - 61.95 } else { b - at };
        if r == 0 && (60. ..62.2).contains(&b) { let slam = 1. - snap((b - 60.) / 0.35); let go = ease(61.55, 62., b); let at = board(s.kit, 61. + MORE, 4.4 - 2.8 * slam, mix(0., 0.74, go), mix(-0.12, 0.655, go)); s.text(times, 'b', &at, mix(3.1, 0.42, go), 0.5, (ONE * 0.55 + g * 1.6) * (ease(62.2, 61.95, b) * (1. + 1.5 * gone(b, 60., 0.4))), 0.25, (12, 0.10 * (1. - go))) }
        if since >= 0. { let fly = if r == 0 { 0. } else { 1. - snap(since / 0.35) }; s.text(times, 'b', &on(4.64 + 0.9 * fly, low - 0.03 * big - 0.5 * fly, 3.0 * fly), 0.50 * big * (1. + 1.3 * fly), 1., (ONE * 0.45 + g * 1.5) * (out * (1. + 1.3 * gone(since, 0., 0.5))), 0.95, (0, 0.)) }
        let base = y - if r == 0 { 0.345 } else { 0.235 }; let whole = 9.3; let part = whole * five / four; let x0 = -4.65; let line = |s: &mut Stage, x: F, w: F, c: V, r: F| { if w > 0.01 { s.wire(v(-x, base, 26.014), v(-(x + w), base, 26.014), c * out, r, 0.045) } };
        line(s, x0 + part.min(whole * p), (whole * p - part).max(0.), ONE * if won { 1.0 } else { 1.8 }, 0.010); line(s, x0, part.min(whole * p), g * 3., 0.014); if !won { let x = x0 + whole * p; s.wire(v(-x, base, 26.016), v(-x - 0.002, base, 26.016), ONE * 14., 0.035, 0.12); s.glow.push(Lamp { p: v(-x, base, 26.4), c: ONE * 1.5 }) } }
    s.burst(92, 1100, v(0., 4.6, 27.6), v(4.5, 1.6, 0.4), v(0., 0.1, 0.5), 16., (b - 60.) * 0.4, 0.95, g); for (r, q) in ROWS.iter().enumerate().skip(1) { s.burst(800 + r as u32, if r < 9 { 110 } else { 260 }, v(-4.2, row_y(r), 26.2), v(0.9, 0.2, 0.1), v(0., 0., 0.4), 5., (b - q.5) * 0.4, 0.6, g) }
}
pub fn moment(kit: &Kit, t: F) -> Moment {
    let b = t / 0.4; let e = kit.ear(t); let mut s = Stage { kit, all: vec![], signs: vec![], wires: vec![], loose: vec![], glow: vec![] }; let g = green();
    let ps: Vec<Pose> = (0..N).map(|i| pose(i, b, kit, &e)).collect(); for p in &ps { s.add(p) }
    let show = |from: F, to: F| ease(from, from + 0.35, b) * ease(to, to - 0.35, b); let white = |k: F| ONE * (1.35 * k);
    // ---- light and words, scene by scene
    if b < 8.6 { let tip = tip(b); s.wire(v(0., 1.42, -80.), v(0., 1.42, tip), (g * 6. + ONE * 1.2) * ease(8.6, 8., b), 0.011, 0.14); s.glow.push(Lamp { p: v(0., 1.42, tip), c: g * 5. }); let k = ease(8.2, 7.8, b);
        let q = board(kit, 4.5, 4.2, -0.88, 0.70); if b > 1.9 { s.text("A video is a", 'l', &q, 0.66, 0., white(show(2.0, 9.) * k), 0.9, (0, 0.)) } if b > 2.9 { let q = board(kit, 4.5, 4.2, -0.88, 0.52); s.text("stack of frames.", 'l', &q, 0.66, 0., white(show(3.0, 9.) * k), 0.9, (0, 0.)) } }
    if (7.9..31.).contains(&b) { for i in 0..41 { let p = &ps[i]; if b > 14.4 && b > comes(i) - 0.05 { continue } let m = Place::turned(p.c, p.yaw, p.pitch, p.roll).m; let n = m[0].cross(m[1]); let em = (1.72 * p.w / kit.wide(&kit.tools[i], 'b')).min(p.h * 0.95); s.text(&kit.tools[i], 'b', &Board { c: p.c - m[1] * (em * 0.25), x: m[0], y: m[1], n }, em, 0.5, ONE * (1.1 * ease(8., 8.8, b)), 0.8, (0, 0.)) }
        // the line of time runs from tool to tool
        let mut o: Vec<usize> = (0..41).filter(|&i| b < 14.4 || b < comes(i) - 0.1).collect(); o.sort_by(|&x, &y| ps[x].c.z.total_cmp(&ps[y].c.z)); let n = ((b - 8.2) * 7.).max(0.) as usize; for (k, w) in o.windows(2).enumerate().take(n) { s.wire(ps[w[0]].c, ps[w[1]].c, hue(k as F / 40.) * (0.55 + 0.8 * e.hit), 0.006, 0.06) }
        if b < 16.6 { let q = board(kit, 12., 5.4, 0., -0.14); s.text("41 tools.", 'b', &q, 1.42, 0.5, white(show(9., 16.6)) * 1.2, 0.95, (6, 0.10)) }
        s.burst(3, 700, v(0., 1.5, 4.), v(3., 2., 8.), O, 9., (b - 8.) * 0.4 * 0.35, 1.6, hue(0.2)); for (k, &c) in COME.iter().enumerate() { s.burst(20 + k as u32, 90, v(0., 1.66, 3.), v(4.6, 2.6, 0.1), v(0., 0., -0.3), 7., (b - c) * 0.4, 0.55, g) } }
    if (24.0..32.).contains(&b) { let k = ease(24., 26., b) * (1. + 1.1 * ease(28., 31., b) * (1. + 0.25 * (t * 46.).sin())); s.wire(v(0., 0.06, 2.985), v(0., 3.26, 2.985), (g * 5. + ONE) * k, 0.012, 0.12); s.glow.push(Lamp { p: v(0., 1.2, 2.9), c: g * (2.5 * k) }) }
    if (27.4..31.1).contains(&b) { let mut d = Dice::new(27, 3); for _ in 0..900 { let start = 27.3 + 3.2 * d.f(); let long = 0.7 + 0.9 * d.f(); let y = 0.3 + 2.8 * d.f(); let away = d.ball(); let x = (b - start) / long; if !(0.0..1.0).contains(&x) { continue } let at = |x: F| { let k = 1. - x * x * x; v(away.x * 3.6 * k, y + away.y * 1.6 * k, 2.95 + away.z * 2.2 * k) }; let (p, q) = (at(x), at((x - 0.03).max(0.))); if p.y < 0.03 { continue } s.loose.push(Wire { a: p, b: q, c: g.mix(ONE, 0.35 * d.f()) * (0.25 + 1.9 * x * x), r: 0.0034, halo: 0.024 }) } }
    if (27.0..32.).contains(&b) { let q = Board { c: v(0., 1.42, 2.96), x: v(1., 0., 0.), y: UP, n: v(0., 0., 1.) }; s.text("One call.", 'b', &q, 0.92, 0.5, white(ease(27., 27.2, b) * (1. + 1.4 * gone(b, 27., 0.4))) * 1.15, 0.95, (0, 0.)) }
    if (39.6..72.1).contains(&b) { number(&mut s, b) }
    for (t0, z0, way) in [(32., 3., 1.), (132. + MORE, -11., -1.)] { if b >= t0 && b < t0 + if way > 0. { 8. } else { 4. } { let k = ease(t0 + 8., t0 + 7.4, b); let y = if way > 0. { 1.66 } else { 1.75 };
        s.wire(v(0., y, z0 - 80. * way), v(0., y, z0 + 200. * way), (g * 6. + ONE * 1.1) * k, 0.011, 0.14); s.fan(v(0., 0.3, z0 + 17. * way), if way > 0. { PI } else { 0. }, 16, 2.5, 0.36, t * 2. + e.wob * 0.4, k * (0.5 + 1.1 * e.mid)); s.burst(5 + t0 as u32, 1100, v(0., 0.14, z0 - 0.05 * way), v(2.4, 0.1, 0.1), v(0., 0., -0.35 * way), 17., (b - t0) * 0.4, 1.7, g);
        s.burst(6 + t0 as u32, 500, v(0., 1.66, z0), v(5., 2.8, 0.1), v(0., 0., -0.2 * way), 10., (b - t0 - 4.) * 0.4, 1.2, hue(0.2)); s.glow.extend((0..5).map(|i| Lamp { p: v(0., 1.2, z0 + i as F * 3. * way), c: g.mix(hex(0x7a3cff), i as F / 4.) * (1.4 * k) })); } }
    if (35.8..39.8).contains(&b) { let q = board(kit, 37., 2.35, -0.74, 0.60); s.text("ffmpeg-skill 5", 'l', &q, 0.40, 0., white(show(36., 38.3)) * 1.2, 0.95, (0, 0.)) }
    // ---- from here on, by the beats of the first plan
    let (now, b, t) = (b, b - MORE, t - MORE * 0.4); let show = |from: F, to: F| ease(from, from + 0.35, b) * ease(to, to - 0.35, b);
    if (47.4..64.).contains(&b) { table(&mut s, b) }
    if (39.8..48.4).contains(&b) { let (p4, p5) = lane((t * 60. + 0.01).floor() / 60. / 0.4); let far = v(1., 0., 0.); let look = if b < 46.6 { Board { c: O, x: far, y: UP, n: v(0., 0., 1.) } } else { Board { c: O, x: -far, y: UP, n: v(0., 0., -1.) } };
        for (x, p, whole, name, c) in [(-1.9, p4, 83.3, "4.40", ONE * 0.9), (1.9, p5, 17.3, "5.0", g * 1.3)] { let q = p.clamp(0., 1.); let z = 3. + 30. * q; if q < 1. { s.wire(v(x, 0.92, 2.), v(x, 0.92, z), c * (if x > 0. { 5. } else { 1.6 } * ease(47.6, 47., b)), 0.010, 0.10); s.glow.push(Lamp { p: v(x, 0.9, z), c: c * (2.5 * ease(47.6, 47., b)) }) }
            if b > 47.6 { continue } let k = ease(39.9, 40.3, b) * if x > 0. { ease(47.4, 46.8, b) } else { ease(47.6, 46.9, b) }; let tail = if x > 0. { 0.0 } else { 0.35 }; let at = Board { c: v(x, 1.86, z - tail), ..look }; let em = if x < 0. && b > 46.6 { ((37.2 - z) * 0.056).clamp(0.40, 0.95) } else { 0.62 }; if b < 44. || x < 0. { s.text(name, 'b', &Board { c: at.c, ..at }, em, 0.5, c * (1.4 * k), 0.95, (0, 0.)); } if x < 0. && b > 46.2 { s.text(&format!("{:.1} s", whole * q), 'b', &Board { c: at.c + v(0., em * 1.05, 0.), ..at }, em * 1.35, 0.5, c * (1.25 * k + 1.5 * gone(b, 44., 0.5)), 0.95, (0, 0.)); } }
        let on = |sx: F, sy: F| { let (o, yaw, pitch, wide, _) = camera(kit, b + MORE, false); let n = v(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()); let x = v(yaw.cos(), 0., -yaw.sin()); let y = n.cross(x); (Board { c: o + (n + x * (sx * wide) + y * (sy * wide)) * 2.6, x, y, n }, wide) }; // written on the lens
        if (39.9..46.8).contains(&b) { let k = ease(39.9, 40.2, b) * ease(44.0, 43.8, b); if k > 0. { let (q, w) = on(0., 0.56); s.text(&format!("{:.1} s", 17.3 * p5.clamp(0., 1.)), 'b', &q, 0.86 * w, 0.5, white(k) * 1.1, 0.95, (0, 0.)); let (q, w) = on(0., 0.42); s.text("cut, vertical, captions, loudness", 'l', &q, 0.27 * w, 0.5, white(k), 0.95, (0, 0.)); }
            let q = Board { c: v(1.9, 0.72, 32.93), x: far, y: UP, n: v(0., 0., 1.) }; let k = ease(43.9, 44., b) * ease(47.6, 47.3, b) * (1. + 1.6 * gone(b, 44., 0.5)); if k > 0. { s.text("17.3 s", 'b', &q, 0.84, 0.5, white(k) * 1.2, 0.95, (0, 0.)); s.text("5.0", 'b', &Board { c: v(1.9, 1.98, 32.93), ..q }, 0.80, 0.5, g * (1.5 * k), 0.95, (0, 0.)) } }
        s.burst(44, 900, v(1.9, 1., 33.), v(2.4, 1.4, 0.4), v(0., 0.2, -0.4), 12., (b - 44.) * 0.4, 1.4, g); }
    if (65.0..95.9).contains(&b) { if b < SAID.1 + 0.3 { let x = 6.66 - 0.112 * (N - 1) as F * ((b - SAID.0) / (SAID.1 - SAID.0)).clamp(0., 1.); let k = ease(65., 65.5, b) * ease(SAID.1 + 0.3, SAID.1, b); s.wire(v(x, 0.15, 24.02), v(x, 3.6, 24.02), (g * 5. + ONE) * k, 0.012, 0.12); s.glow.push(Lamp { p: v(x, 1.2, 24.4), c: g * (3. * k) }) }
        let near = Board { c: O, x: v(-1., 0., 0.), y: UP, n: v(0., 0., -1.) }; let mid = |a: F, z: F| { let (mut n, mut x) = (0., 0.); for i in 0..N { let t = SAID.0 + (SAID.1 - SAID.0) * i as F / (N - 1) as F; if t >= a && t < z { x += ps[i].c.x; n += 1. } } x / F::max(n, 1.) };
        for (w, a, z, g_) in [("Um,", 65.7, 67.3, 0), ("uh,", 67.4, 68.7, 1), ("you just say what", 68.8, 71.5, 9), ("um,", 71.5, 73., 2), ("should change.", 73.1, 75.6, 9)] { let mut k = ease(a, a + 0.2, b) * ease(83.7, 83.2, b); let mut c = v(mid(a, z), 3.72, 24.); if g_ < 3 { let age = (b - FALLS[g_]).max(0.) * 0.4; c.y -= 6.5 * age * age; k *= ease(FALLS[g_] + 1.8, FALLS[g_] + 1.2, b); if c.y < 0.1 { continue } } s.text(w, 'b', &Board { c, ..near }, 0.52, 0.5, if g_ < 3 { hex(0xff7a1c) * (1.5 * k) } else { white(k) }, 0.95, (0, 0.)) }
        if b > 83.2 { s.text("you just say what should change.", 'b', &Board { c: v(0., 3.72, 24.), ..near }, 0.60, 0.5, white(ease(83.2, 83.7, b) * ease(95.9, 95.2, b)), 0.95, (0, 0.)) }
        for (q, &at) in FALLS.iter().enumerate() { let (a, z) = [(65.7, 67.3), (67.4, 68.7), (71.5, 73.)][q]; let x = { let i0 = ((a - SAID.0) / (SAID.1 - SAID.0) * (N - 1) as F) as usize; let i1 = ((z - SAID.0) / (SAID.1 - SAID.0) * (N - 1) as F) as usize; (ps[i0].c.x + ps[i1.min(N - 1)].c.x) * 0.5 }; s.burst(78 + q as u32, 420, v(x, 0.05, 24.3), v(1.5, 0.05, 0.6), v(0., 0.3, 0.3), 8., (b - at) * 0.4 - 0.48, 1.0, hex(0xff7a1c)) }
        if (77.9..84.6).contains(&b) { let q = board(kit, 81. + MORE, 6.6, 0., 0.60); s.text("The um goes.", 'l', &q, 1.20, 0.5, white(show(78., 84.6)), 0.95, (0, 0.)) } if (85.8..91.8).contains(&b) { let q = board(kit, 88. + MORE, 6.6, 0., 0.62); s.text("The words stay.", 'l', &q, 1.20, 0.5, white(show(86., 91.7)), 0.95, (0, 0.)) } }
    if (95.9..104.5).contains(&b) { let k = ease(104.5, 103.6, b); for q in 0..10 { let a = q as F / 10. * TAU + b * 0.12; s.wire(v(1.95 * a.cos(), 1.75 + 1.15 * a.sin(), 60.), v(1.95 * a.cos(), 1.75 + 1.15 * a.sin(), -60.), hue(q as F * 0.1 + b * 0.05) * (k * (0.6 + 1.5 * e.mid)), 0.009, 0.10) } s.fan(v(0., 0.3, -30.), 0., 14, 2.2, 0.4, t * 2., k * (0.4 + e.mid)); s.burst(96, 900, v(0., 1.75, 24.), v(5., 2.6, 0.4), v(0., 0., 0.5), 15., (b - 96.) * 0.4, 1.2, g) }
    if (104.0..112.2).contains(&b) { let n = (((t * 60. + 0.01).floor() / 60. / 0.4 - 105.) * 16.).clamp(0., 72.) as usize; let q = Board { c: v(0., 4.75, -14.), x: v(-1., 0., 0.), y: UP, n: v(0., 0., -1.) }; let k = show(104.4, 112.2); s.text(&format!("{n} of 72"), 'b', &q, 1.7, 0.5, ONE.mix(g * 1.6, ease(108.5, 109.5, b)) * (1.3 * k * (1. + 1.2 * gone(b, 109.5, 0.5))), 0.9, (6, 0.12)); s.text("requests done right", 'l', &Board { c: v(0., 4.05, -13.98), ..q }, 0.56, 0.5, white(k), 0.95, (0, 0.)); s.fan(v(0., 0.3, -34.), 0., 16, 2.3, 0.5, t * 2., k * (0.35 + e.mid)) }
    if (111.8..124.3).contains(&b) { sparks(&mut s, b, t, &e) }
    if (123.8..132.2).contains(&b) { let k = show(123.8, 132.2); s.fan(v(0., 0.3, -30.), 0., 18, 2.7, 0.55, t * 2.4, k * (0.4 + 1.4 * e.mid)); for (q, at) in [124., 126., 128., 130.].iter().enumerate() { s.burst(124 + q as u32, 520, v(0., 1.6, -13.), v(3., 2., 3.), O, 13., (b - at) * 0.4, 0.9, hue(0.2 * q as F)) } s.wire(v(0., 2., -13.), v(0., 40., -13.), (g * 5. + ONE) * k, 0.014, 0.16); s.wire(v(0., 0., -13.), v(0., 2., -13.), (g * 5. + ONE) * k, 0.014, 0.16); s.glow.push(Lamp { p: v(0., 1.6, -13.), c: g * (4. * k) }) }
    if b >= 136. { let k = ease(136., 136.3, b); s.wire(v(0., 1.95, -10.98), v(0., 4.15, -10.98), (g * 4.5 + ONE * 0.6) * k, 0.016, 0.12); s.wire(v(0., 3.05, -10.96), v(0., 3.051, -10.96), g * (26. * k), 0.075, 0.16); s.glow.push(Lamp { p: v(0., 2.4, -10.), c: g * 3. }); s.burst(136, 1100, v(0., 3., -11.), v(2., 1.6, 0.2), v(0., 0., 0.3), 14., (b - 136.) * 0.4, 1.7, g);
        let q = Board { c: v(0., 1.18, -10.9), x: v(-1., 0., 0.), y: UP, n: v(0., 0., -1.) }; let end = ease(150., 149.2, b); s.text("ffmpeg-skill 5", 'l', &q, 0.98, 0.5, white(ease(137., 137.6, b) * end) * 1.15, 0.95, (0, 0.)); s.text("npx ffmpeg-skill setup", 'l', &Board { c: v(0., 0.52, -10.9), ..q }, 0.42, 0.5, g * (1.5 * ease(139., 139.6, b) * end), 0.95, (0, 0.)); s.text("every pixel of this film is drawn by code", 'l', &Board { c: v(0., 0.17, -10.9), ..q }, 0.215, 0.5, ONE * (0.85 * ease(141.5, 142.3, b) * end), 0.95, (0, 0.));
        for (r, w) in ["timed on 65 s of 1080p talk, 4 cores, no GPU", "72: 24 requests, 3 times each"].iter().enumerate() { s.text(w, 'l', &Board { c: v(0., 4.98 - 0.23 * r as F, -10.9), ..q }, 0.17, 0.5, ONE * (0.55 * ease(142.5, 143.3, b) * end), 0.95, (0, 0.)) } }
    // dust in the air, for the feeling of speed
    for (from, to, z0, z1) in [(39.6, 48., -2., 42.), (95.8, 105., -14., 34.)] { let k = ease(from, from + 0.4, b) * ease(to, to - 0.6, b); if k > 0. { for i in 0..620 { let r = |n: usize| hash(i as i32, n as i32, 53); let p = v((r(1) - 0.5) * 9., 0.1 + 4.2 * r(2), z0 + (z1 - z0) * r(3)); let c = PALE.mix(hue(r(4)), 0.5) * (k * (0.25 + 1.3 * r(5).powi(3))); s.loose.push(Wire { a: p, b: p + v(0., 0.004, 0.), c, r: 0.004, halo: 0.02 }) } } }
    // ---- the place, by the beats of the song
    let (b, t) = (now, t + MORE * 0.4);
    let mut deck = Deck::default(); tidy(&mut s.all); deck.sheets(&kit.words, &s.all); tidy(&mut s.signs); deck.sheets(&kit.words, &s.signs); let lamps: Vec<Lamp> = (0..24).map(|i| Lamp { p: v(if i % 2 == 0 { -13.5 } else { 13.5 }, 5.2, -44. + 4.4 * i as F), c: v(1., 0.74, 0.46) * (6. - 5.4 * ease(80., 81., b) * ease(96.6, 95.6, b)) }).collect();
    for l in &lamps { s.wires.push(wires_of(l, 0.09, 0.40)) } deck.wires(&s.wires); deck.loose(&mut s.loose); let (o, yaw, pitch, wide, roll) = camera(kit, b, true); let f = v(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
    let ring = [(32., v(0., 0., 3.)), (40., v(0., 0., 4.)), (44., v(0.4, 0., 3.)), (48., v(0., 0., 4.)), (52., v(0., 0., 3.1)), (56., v(0., 0., 3.1)), (60., v(0., 0., 4.)), (64., v(0., 0., 3.4)), (68., v(0., 0., 3.4)), (76., v(1.9, 0., 33.)), (92., v(0., 0., 26.)), (128., v(0., 0., 24.)), (164., v(0., 0., -11.)), (168., v(0., 0., -11.))].iter().filter(|q| b >= q.0).last().map_or((O, 9., 0.), |q| (q.1, (b - q.0) * 0.4 + 0.08, 0.05 * gone(b, q.0, 2.5)));
    let flash: F = [32., 128., 168.].iter().map(|&h| gone(b, h, 0.22)).sum(); let dark = 1. - 0.75 * ease(31.0, 31.3, b) * (if b < 32. { 1. } else { 0. }) - 0.6 * ease(167., 167.2, b) * (if b < 168. { 1. } else { 0. });
    let split: F = HITS.iter().map(|&(at, s)| s * gone(b, at, 0.35)).sum::<F>().min(3.2) * 0.0016;
    Moment { split, deck: deck.close(), quay: Quay { lamps, glow: s.glow, wet: 0.35, ring, night: hex(0x0A1C33) * 1.5, shore: 1., t, edge: EDGE, north: 0.12 + 0.85 * ease(128., 132., b) * ease(168., 169., b).mul_add(-0.25, 1.) + 0.24 * ease(32., 33., b) * ease(96., 94., b), tall: { let e2 = kit.ear(t - 0.05); [0.25 + 0.75 * e2.sub, 0.25 + 0.75 * e2.mid, 0.25 + 0.75 * e2.high] }, map: Default::default() }, cam: Cam { o, to: o + f, roll, wide }, gain: 0.92 * dark * (1. + 0.7 * flash) * ease(-0.5, 0.25, b) * ease(182., 180.8, b) }
}
/// 24,666 sparks, one for every token; 18,509 of them are blown away
fn sparks(s: &mut Stage, b: F, t: F, e: &Ear) {
    let (big, small) = (24_666usize, 6_157usize); let q = Board { c: v(0., 2.35, -14.), x: v(-1., 0., 0.), y: UP, n: v(0., 0., -1.) }; let kit = s.kit;
    let spots = |text: &str, em: F, n: usize, seed: u32| { let mut at = vec![]; let mut pen = -kit.wide(text, 'b') * em * 0.5; for c in text.chars() { let (i, go) = kit.map[&('b', c)]; at.push((pen, i)); pen += (go - 0.035) * em } let full = -at[0].0 * 2.; let mut d = Dice::new(seed, 9); let mut o = Vec::with_capacity(n);
        while o.len() < n { let (x, y) = (d.f() * full - full * 0.5, (d.f() * 0.95 - 0.18) * em); let k = at.iter().rposition(|a| a.0 <= x).unwrap_or(0); if kit.words[at[k].1].at((x - at[k].0) / em, y / em) < -0.006 { o.push(v(x, y, (d.f() - 0.5) * 0.35)) } } o };
    let a = spots("24,666", 2.9, big, 1); let z = spots("6,157", 3.3, small, 2); let come = snap((b - 111.9) / 1.6); let blow = b - 116.; let k = s.kit; let _ = k; let out = ease(124.3, 123.7, b);
    for i in 0..big { let r = |n: usize| hash(i as i32, n as i32, 41); let from = v((r(1) - 0.5) * 22., r(2) * 9., (r(3) - 0.5) * 14. + 2.); let mut p = from.mix(a[i], come); let jit = v(noise(i as F * 0.37, t * 2.3) - 0.5, noise(i as F * 0.73, t * 2.1) - 0.5, 0.) * (0.05 + 0.10 * e.wob); p += jit; let mut old = p; let mut c = g_of(i).mix(ONE, 0.35 * r(4)) * (0.55 + 1.6 * r(5) * r(5)); let mut len = 0.012;
        if blow > 0. { if i < small { let d = 0.35 + 0.9 * r(6); let h = |x: F| snap((x - d * 0.4) / 1.3); let swirl = |x: F| { let w = (h(x) * PI).sin(); v((r(7) - 0.5) * 2.4, (r(8) - 0.2) * 1.8, (r(9) - 0.5) * 2.) * w }; p = a[i].mix(z[i], h(blow)) + swirl(blow) + jit; old = a[i].mix(z[i], h(blow - 0.05)) + swirl(blow - 0.05) + jit; c = green().mix(ONE, 0.25 * r(4)) * (0.9 + 2.2 * r(5) * r(5)); }
            else { let start = 0.7 * (0.5 - a[i].x / 11.) + 0.25 * r(6); let fly = |x: F| { let g = (x - start).max(0.) * 0.4; let turn = v(noise(a[i].x * 0.7 + g * 2., a[i].y * 0.9 + 3.) - 0.5, noise(a[i].y * 0.8 + 9., a[i].x * 0.6 + g * 1.7) - 0.4, r(9) - 0.5); a[i] + jit + (v(-7.5, 1.6, 3.0) * (0.6 + 0.9 * r(8)) * (g * g * 2.4 + g * 0.6) - turn * (-5.5 * g)) }; p = fly(blow); old = fly(blow - 0.05); let life = 1. - (blow - start).max(0.) / (2.2 + 2.2 * r(7)); if life <= 0. { continue } c = hue(0.55 + 0.3 * r(5)).mix(hex(0xff8a2c), r(4)) * (life * (0.6 + 1.8 * r(6))); } let d = (p - old).len(); len = (d * 0.35).clamp(0.012, 0.35); }
        let w = q.c + q.x * p.x + UP * p.y - v(0., 0., p.z); let dir = if (p - old).len() > 1e-3 { let d = (p - old).unit(); q.x * d.x + UP * d.y - v(0., 0., d.z) } else { q.x }; if w.y < 0.02 { continue } s.loose.push(Wire { a: w, b: w - dir * len, c: c * (out * 0.9), r: 0.0052, halo: 0.022 }) }
    let show = |f: F, u: F| ease(f, f + 0.35, b) * ease(u, u - 0.35, b); for (w, f, u) in [("tokens for the same work: 4.40", 113., 116.1), ("tokens for the same work: 5.0", 118., 123.8)] { if b > f && b < u { s.text(w, 'l', &Board { c: v(0., 1.15, -13.9), ..q }, 0.62, 0.5, ONE * (1.35 * show(f, u)), 0.95, (0, 0.)) } }
}
fn g_of(i: usize) -> V { hue(0.12 + 0.5 * hash(i as i32, 3, 17)) }
