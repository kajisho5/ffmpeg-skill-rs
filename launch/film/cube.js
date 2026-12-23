// Bars 40 to 48, the second drop: one block, turned once on every beat, and every side is another wish.
import { T, RoundedBoxGeometry, W, BEAT, BAR, clamp, mix, ramp, out, inn, io, expo, back, spring, hit, pulse, random, noise, steel, lit, label, frame, card, solid, Reel, Drawn, look, say, shade, level, LIT, TEXT, SOFT, shoot, paper, env, screen, wide, pen, tick } from './stage.js';

// what is asked for, the folder of its pictures, its shape, and how it turns
const WISHES = [
  ['--frame 9:16', '01', 9 / 16], ['--frame 1:1', '02', 1], ['--frame 4:5', '03', 4 / 5], ['--flip h', '04', 16 / 9], ['--fit blur', '05', 9 / 16], ['--grayscale', '06', 16 / 9], ['--rotate 90', '07', 9 / 16], ['--speed 2', '08', 16 / 9],
  ['--captions auto', '09', 16 / 9], ['--title "Sunday"', '10', 16 / 9], ['--bars', '11', 9 / 16], ['--logo logo.png', '12', 16 / 9], ['--cut 2-4', '13', 16 / 9], ['a.mp4 b.mp4', '14', 16 / 9], ['--fade 1', '15', 16 / 9], ['--speed 0.5', '16', 16 / 9],
  ['--lufs -14', '17', 16 / 9], ['--music song.mp3', '18', 16 / 9], ['--no-pauses', '19', 16 / 9], ['-o clip.gif', '20', 16 / 9], ['--from 0:02 --to 0:06', '21', 16 / 9], ['--max-mb 10', '22', 16 / 9], ['-o frame.jpg', '23', 16 / 9], ['--for tiktok', '24', 9 / 16],
];
const AXIS = 'yyxyyxyxyyxyyxyyxyxyyxyy';
let scene, camera, block, sides = {}, edges = [], reels, streaks, sun, rim, under, ring, tiles = [], words = [], crown, bits = [], floor;
const shape = a => a > 1.2 ? [5.7, 5.7 / a] : a > 0.9 ? [4.5, 4.5] : a > 0.7 ? [3.9, 4.875] : [2.9, 5.155];
// the wishes about sound, drawn from the talk's own loudness
let wave = [], kept = [];
const bars = (p, w, h, n, f, colour) => { const s = w / n; for (let i = 0; i < n; i++) { const v = Math.max(0.02, f(i)); p.fillStyle = colour(i, v); p.beginPath(); p.roundRect(i * s + s * 0.2, h / 2 - v * h * 0.42, s * 0.6, v * h * 0.84, s * 0.3); p.fill(); } };
const ground = (p, w, h) => { p.fillStyle = '#16161b'; p.fillRect(0, 0, w, h); };
const louder = (p, t, w, h) => { ground(p, w, h); const k = mix(0.22, 0.92, back(ramp(t, 0.3, 0.48))); bars(p, w, h, 46, i => (wave[470 + i * 3] || 0) * k * (0.92 + 0.08 * Math.sin(t * 20 + i)), () => k > 0.5 ? LIT : '#8a8a96'); p.fillStyle = 'rgba(62,207,142,.9)'; p.fillRect(0, h * 0.115, w, 4); p.font = '700 34px "Mono X"'; p.textAlign = 'right'; p.fillText('-14 LUFS', w - 22, h * 0.115 + 40); };
const under2 = (p, t, w, h) => { ground(p, w, h); const talk = i => wave[470 + i * 3 + Math.floor(t * 8)] || 0; bars(p, w, h, 46, i => (0.72 - talk(i) * 0.5) * (0.5 + 0.5 * Math.abs(Math.sin(i * 1.7 + t * 9))), () => '#4a4a58'); bars(p, w, h, 46, i => talk(i) * 0.8, () => LIT); };
const tighter = (p, t, w, h) => { ground(p, w, h); const k = 1 - io(ramp(t, 0.24, 0.5)), all = []; let last = 0; for (const [a, b] of kept) { all.push([last, a, k], [a, b, 1]); last = b; } const total = all.reduce((q, [a, b, m]) => q + (b - a) * m, 0); let x = (w - total / 31 * w * 1.0) / 2; for (const [a, b, m] of all) { const ww = (b - a) * m / 31 * w; if (m === 1) { p.fillStyle = 'rgba(255,214,10,.16)'; p.beginPath(); p.roundRect(x + 2, h * 0.2, ww - 4, h * 0.6, 12); p.fill(); } const n = Math.max(1, Math.round((b - a) * 4)); for (let i = 0; i < n && ww > 4; i++) { const v = Math.max(0.03, wave[Math.round((a + (i + 0.5) / n * (b - a)) * 30)] || 0); p.fillStyle = m === 1 ? LIT : '#5a5a68'; p.fillRect(x + (i + 0.25) / n * ww, h / 2 - v * h * 0.25, ww / n * 0.5, v * h * 0.5); } x += ww; } };

export async function make(d) {
  scene = new T.Scene(); scene.background = new T.Color('#060608'); scene.fog = new T.Fog('#060608', 10, 40); camera = new T.PerspectiveCamera(36, 1, 0.1, 90);
  sun = new T.DirectionalLight('#ffffff', 1.8); sun.position.set(2, 5, 9); scene.add(sun); rim = new T.PointLight('#ffd60a', 0, 20, 1.3); rim.position.set(0, 0, -4); scene.add(rim); under = new T.PointLight('#8fa0ff', 14, 20, 1.3); under.position.set(5, -3, 2); scene.add(under);
  wave = d.wave; kept = d.plan.kept; const drawn = {17: louder, 18: under2, 19: tighter};
  reels = WISHES.map(w => drawn[w[1]] ? new Drawn(960, 540, drawn[w[1]]) : new Reel('w/' + w[1], w[1] === '23' ? 1 : 36)); block = new T.Group(); scene.add(block);
  const plane = new T.PlaneGeometry(1, 1), core = new T.Mesh(new T.BoxGeometry(1, 1, 1), steel({color: '#17171c'})); block.add(core); block.userData.core = core;
  for (const n of ['front', 'side', 'top']) { const m = new T.Mesh(plane, screen(null, 1)); sides[n] = m; block.add(m); }
  for (let i = 0; i < 12; i++) { const m = new T.Mesh(new T.BoxGeometry(1, 1, 1), lit(1.4)); edges.push(m); block.add(m); }
  const r = random(5); streaks = new T.InstancedMesh(new T.BoxGeometry(0.025, 0.025, 1), new T.MeshBasicMaterial({color: '#ffffff'}), 220); streaks.userData.s = Array.from({length: 220}, () => ({a: r() * 6.283, r: 3.2 + r() * 9, z: r() * 60, v: 14 + r() * 26, c: r()})); streaks.frustumCulled = false; for (let i = 0; i < 220; i++) streaks.setColorAt(i, new T.Color('#fff')); scene.add(streaks);
  // the call itself, bent into a ring of solid letters
  const call = 'ffmpeg-skill edit talk.mp4 -o out.mp4 --from 0:10 --to 0:40 --no-pauses --frame 9:16 --captions auto --logo logo.png --music song.mp3 --lufs -14 --for tiktok '; ring = new T.Group(); const R = 3.35, size = 0.52, adv = size * 0.6, turns = call.length * adv / (2 * Math.PI * R); ring.userData = {R, n: call.length, turns};
  const white = paper({roughness: 0.35, transparent: true}), gold = new T.MeshStandardMaterial({color: '#ffd60a', emissive: '#ffb800', emissiveIntensity: 0.35, roughness: 0.4, envMap: env, envMapIntensity: 0.4}), darkside = steel({color: '#3a3a44', roughness: 0.4});
  [...call].forEach((ch, i) => { if (ch === ' ') return; const flag = / -/.test(call.slice(0, i + 1).replace(/ [^- ][^ ]*$/, '')) && /(^| )-[^ ]*$/.test(call.slice(0, i + 1)), g = solid(ch, {size, depth: 0.22, bevel: 0.012, face: 'mono', mat: flag ? [gold, darkside] : [white, darkside]}), a = i / call.length * turns * Math.PI * 2; g.userData.a = a; g.userData.i = i; ring.add(g); words.push(g); }); ring.userData.yellow = [paper({color: '#ffd60a', emissive: '#ffb800', emissiveIntensity: 0.6}), lit(1.6)]; scene.add(ring);
  crown = wide(solid('ONE ENCODE.', {depth: 0.34, mat: [paper({roughness: 0.35, envMapIntensity: 0.5}), lit(1.3)]}), 4.7); scene.add(crown);
  for (let i = 0; i < 60; i++) { const m = new T.Mesh(new RoundedBoxGeometry(1, 1, 1, 2, 0.1), i % 3 ? steel() : lit(1.4)); m.userData = {a: r() * 6.283, b: r() * 2 - 1, v: 3 + r() * 9, s: 0.06 + r() * 0.16, q: r() * 9}; scene.add(m); bits.push(m); }
}

const m4 = new T.Matrix4(), q0 = new T.Quaternion(), v3 = new T.Vector3(), s3 = new T.Vector3(), tint = new T.Color();
function box(w, h, d) {
  block.userData.core.scale.set(w - 0.01, h - 0.01, d - 0.01); const e = 0.035, set = (i, x, y, z, a, b, c) => { edges[i].position.set(x, y, z); edges[i].scale.set(a, b, c); }; let i = 0;
  for (const y of [-1, 1]) for (const z of [-1, 1]) set(i++, 0, y * h / 2, z * d / 2, w + e, e, e); for (const x of [-1, 1]) for (const z of [-1, 1]) set(i++, x * w / 2, 0, z * d / 2, e, h + e, e); for (const x of [-1, 1]) for (const y of [-1, 1]) set(i++, x * w / 2, y * h / 2, 0, e, e, d + e);
}

export async function draw(t) {
  const bar = t / BAR, L = level(t), u = t - 40 * BAR, k = Math.min(23, Math.floor(u / BEAT)), f = u / BEAT - k, last = bar >= 46, kick = pulse(t, BAR, 0.4), snare = pulse(t - 2 * BEAT, BAR, 0.3), jolt = Math.max(kick, snare * 0.8), tap = pulse(t, BEAT, 0.22);
  look.bloom = 0.3 + L.mid * 0.12; look.edge = 1.0; look.split = 0.003 + jolt * 0.012; look.flash = hit(t, 40 * BAR, 0.2) * 0.95; look.dark = 0; look.vignette = 0.95; look.zoom = tap * 0.07 + hit(t, 40 * BAR, 0.5) * 0.4; look.twist = 0;
  const sh = jolt * 0.07 + L.low * 0.03; camera.position.set(noise(t * 24, 1) * sh, 0.1 + noise(t * 24, 2) * sh, 11.2 - tap * 0.25); camera.lookAt(0, last ? 0 : -0.28, 0); camera.rotation.z = Math.sin(t * 0.7) * 0.02; rim.intensity = 22 * (0.4 + L.mid); sun.intensity = 1.9;
  // rushing lines
  const st = streaks.userData.s; st.forEach((q, i) => { const z = ((q.z + u * q.v * (1 + L.all * 0.4)) % 60) - 48; v3.set(Math.cos(q.a) * q.r, Math.sin(q.a) * q.r, z); s3.set(1, 1, 1.5 + q.v * 0.12); m4.compose(v3, q0, s3); streaks.setMatrixAt(i, m4); const b = (0.12 + 0.5 * L.high + 0.35 * tap) * ramp(z, -48, -20); q.c < 0.3 ? tint.setRGB(b * 2.2, b * 1.8, 0.02) : tint.setRGB(b, b, b * 1.05); streaks.setColorAt(i, tint); }); streaks.instanceMatrix.needsUpdate = true; streaks.instanceColor.needsUpdate = true;
  block.visible = true; ring.visible = last; crown.visible = false; bits.forEach(m => m.visible = false);
  const now = WISHES[k], next = WISHES[Math.min(23, k + 1)], ax = AXIS[k], go = k === 23 ? 0 : Math.pow(ramp(f, 0.6, 1.0), 1.9), sq = 1 + tap * 0.05;
  const [w1, h1] = shape(now[2]), [w2, h2] = shape(next[2]);
  if (!last) {
    await reels[k].show(0.27 + f * BEAT); await reels[Math.min(23, k + 1)].show(Math.max(0, (f - 1) * BEAT + 0.27)); const g = go, came = k ? AXIS[k - 1] : '', bump = Math.exp(-f * 7) * Math.sin(f * 16) * 0.16;
    for (const n in sides) sides[n].visible = false; const put = (n, reel) => { const m = sides[n]; m.visible = true; if (m.material.map !== reel.texture) { m.material.map = reel.texture; m.material.needsUpdate = true; } return m; };
    let W0, H0, D0; if (ax === 'y') { W0 = w1; D0 = w2; H0 = mix(h1, h2, clamp(g)); } else { H0 = h1; D0 = h2; W0 = mix(w1, w2, clamp(g)); } box(W0, H0, D0);
    const A = put('front', reels[k]); A.position.set(0, 0, D0 / 2 + 0.004); A.rotation.set(0, 0, 0); A.scale.set(W0, H0, 1); A.material.color.setScalar(1);
    if (go > 0) { if (ax === 'y') { const s = put('side', reels[k + 1]); s.position.set(W0 / 2 + 0.004, 0, 0); s.rotation.set(0, Math.PI / 2, 0); s.scale.set(D0, H0, 1); } else { const s = put('top', reels[k + 1]); s.position.set(0, H0 / 2 + 0.004, 0); s.rotation.set(-Math.PI / 2, 0, 0); s.scale.set(W0, D0, 1); } }
    const near = mix(D0 / 2, (ax === 'y' ? W0 : H0) / 2, clamp(g)); block.rotation.set(ax === 'x' ? g * Math.PI / 2 : 0, ax === 'y' ? -g * Math.PI / 2 : 0, 0); block.position.set(0, 0.38, -near); block.scale.setScalar(sq);
    // at rest it leans a little, so it is seen to be a block
    const lean = 1 - clamp(g * 3); block.rotation.y += Math.sin(t * 1.4) * 0.13 * lean; block.rotation.x += Math.cos(t * 1.1) * 0.05 * lean; if (came === 'y') block.rotation.y -= bump; else if (came === 'x') block.rotation.x += bump;
    for (const e of edges) e.material.emissiveIntensity = 0.7 + tap * 1.6 + L.mid * 0.6;
  } else {
    // ---- all of it in one call: the ring of the command goes round the block
    const v = t - 46 * BAR, b8 = v / BEAT; await reels[23].show((v * 0.8) % 1.1); const [w, h] = shape(9 / 16), s = 0.62; box(w, h, w * 0.5); for (const n in sides) sides[n].visible = false; const m = sides.front; m.visible = true; m.material.map = reels[23].texture; m.position.set(0, 0, w * 0.25 + 0.004); m.rotation.set(0, 0, 0); m.scale.set(w, h, 1);
    const shrink = inn(ramp(b8, 6.3, 7)); block.position.set(0, 0.1, 0); block.scale.setScalar(s * (1 + jolt * 0.05) * (1 - shrink)); block.rotation.set(0.05, Math.sin(v * 1.1) * 0.55, 0); for (const e of edges) e.material.emissiveIntensity = 0.9 + tap * 1.4 + L.mid;
    const grow = clamp(b8 / 5.4) * ring.userData.n; ring.rotation.set(0.16 + Math.sin(v) * 0.03, -v * 0.62 - 0.6, 0.06); ring.position.y = 0.2; ring.scale.setScalar(1 - shrink);
    for (const g of words) { const i = g.userData.i, e = spring((grow - i) / 14, 1.6, 5), a = g.userData.a; g.visible = grow > i; const rr = ring.userData.R * mix(1.9, 1, clamp(e, 0, 1.2)); g.position.set(Math.sin(a) * rr, 1.25 - (a / (Math.PI * 2)) * 0.92, Math.cos(a) * rr); const facing = Math.cos(a + ring.rotation.y); g.visible = g.visible && facing > -0.12; g.rotation.set(0, a, 0); g.scale.setScalar(0.52 * clamp(e, 0.01, 1.25)); }
    look.zoom += shrink * 0.3; look.flash = Math.max(look.flash, hit(t, 47.75 * BAR, 0.18) * 0.7); look.bloom += shrink * 0.4;
    if (b8 >= 7) { block.visible = ring.visible = false; crown.visible = true; const c = spring(b8 - 7, 2.2, 7); crown.scale.setScalar(crown.userData.size * mix(1.8, 1, clamp(c, 0, 1.2))); crown.position.set(0, 0, 0); bits.forEach(m => { const q = m.userData, d = q.v * (1 - Math.exp(-(b8 - 7) * 1.6)); m.visible = true; const y = q.b, rr = Math.sqrt(1 - y * y); m.position.set(Math.cos(q.a) * rr * d, y * d, Math.sin(q.a) * rr * d); m.scale.setScalar(q.s); m.rotation.set(q.q + t * 4, t * 3, q.q); }); }
  }
  shoot(scene, camera, t);
  if (!last) {
    shade(0.75, 0.8); const over = go > 0.3, word = over ? next[0] : now[0], e = over ? clamp((f - 0.81) / 0.12) : 1; pen.save(); pen.translate(W / 2, W * 0.905); pen.scale(mix(1.25, 1, clamp(e)), mix(1.25, 1, clamp(e))); let px = 62; pen.font = `700 ${px}px "Mono X"`; pen.textAlign = 'center'; pen.textBaseline = 'middle'; pen.shadowColor = 'rgba(255,200,0,.45)'; pen.shadowBlur = 24; pen.fillStyle = LIT; pen.fillText(word, 0, 0); pen.restore();
  } else if (bar < 47.75) say('As many wishes as you like.', {t, at: 46 * BAR, till: 47.7 * BAR, y: 0.925, size: 56, step: BEAT / 2, lit: [1, 2]});
}
