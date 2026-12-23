// Bars 32 to 40, the second build: what changed, in measured numbers; then everything is drawn into one block.
import { T, RoundedBoxGeometry, W, BEAT, BAR, clamp, mix, ramp, out, inn, io, expo, back, spring, hit, pulse, random, noise, steel, lit, frame, solid, look, say, shade, level, LIT, TEXT, SOFT, shoot, paper, env, wide, pen, seenAt, label } from './stage.js';

let scene, camera, sets, sun, rim, floor, grid, cols = [], blocks = [], heart, digits = {};
const END = 38.4, STEEL = () => steel({color: '#8a8a9a', metalness: 0.55, roughness: 0.42}), number = (text, yellow) => { const g = solid(text, {depth: 0.3, mat: yellow ? [paper({color: '#ffd60a', emissive: '#ffb800', emissiveIntensity: 0.45}), lit(1)] : [paper({roughness: 0.35, envMapIntensity: 0.5}), steel({color: '#6a6a78'})]}); return g; };

export async function make() {
  sets = await (await fetch('tex/numbers.json')).json(); sets.forEach((s, i) => s.to = i + 1 < sets.length ? sets[i + 1].from : END);
  scene = new T.Scene(); scene.background = new T.Color('#08080b'); scene.fog = new T.Fog('#08080b', 12, 32); camera = new T.PerspectiveCamera(34, 1, 0.1, 70);
  sun = new T.DirectionalLight('#ffffff', 2.0); sun.position.set(-4, 7, 8); sun.castShadow = true; sun.shadow.mapSize.set(1024, 1024); Object.assign(sun.shadow.camera, {left: -7, right: 7, top: 7, bottom: -7, far: 30}); sun.shadow.normalBias = 0.03; scene.add(sun); rim = new T.PointLight('#ffd60a', 0, 20, 1.4); rim.position.set(3, 1, 2.5); scene.add(rim); heart = new T.PointLight('#ffcf3a', 0, 18, 1.5); heart.position.set(0, 0.6, 0.5); scene.add(heart);
  floor = new T.Mesh(new T.PlaneGeometry(90, 90), new T.MeshStandardMaterial({color: '#0c0c11', metalness: 0.75, roughness: 0.3, envMap: env, envMapIntensity: 0.3})); floor.rotation.x = -Math.PI / 2; floor.position.y = -2.2; floor.receiveShadow = true; scene.add(floor);
  // a column is a pile of plates: each is a part of what is counted
  const plate = new RoundedBoxGeometry(1, 1, 1, 2, 0.08);
  for (const s of sets) { const most = Math.max(...s.cols.map(c => c[1])), n = s.cols.length; s.group = new T.Group(); s.piles = s.cols.map(([name, v, text], i) => { const mine = i === n - 1, h = 3.0 * v / most, count = v ? Math.max(1, Math.round(h / 0.105)) : 0, m = new T.InstancedMesh(plate, mine ? lit(0.55) : STEEL(), Math.max(1, count)); if (!count) m.visible = false; m.castShadow = true; m.frustumCulled = false; const x = (i - (n - 1) / 2) * (n === 2 ? 2.5 : 1.95), g = wide(number(text, mine), n === 2 ? 1.9 : 1.55, 0.92); g.position.x = x; s.group.add(m, g); return {m, g, x, h, count, name, mine}; }); scene.add(s.group); }
  const r = random(3), geo = new RoundedBoxGeometry(1, 1, 1, 3, 0.09); for (let i = 0; i < 41; i++) { const m = new T.Mesh(geo, i % 4 ? steel({roughness: 0.45}) : lit(0.75)); m.userData = {a: i * 2.39996, r: 1.6 + Math.sqrt(i) * 0.42, y: (r() - 0.5) * 4.2, s: 0.3 + r() * 0.28, q: new T.Vector3(r() - 0.5, r() - 0.5, r() - 0.5).multiplyScalar(6), l: r()}; scene.add(m); blocks.push(m); }
}
const m4 = new T.Matrix4(), q0 = new T.Quaternion(), v3 = new T.Vector3(), s3 = new T.Vector3(), e3 = new T.Euler();

export async function draw(t) {
  const bar = t / BAR, L = level(t), tap = pulse(t, BEAT, 0.25), rise = ramp(bar, 36, 39.7); look.bloom = 0.3 + rise * 0.15; look.edge = 1.0; look.split = 0.002 + rise * 0.004; look.flash = 0; look.vignette = 0.95; look.zoom = 0; look.twist = 0; look.dark = 1 - out(ramp(bar, 32, 32.3));
  const S = sets.findIndex(s => bar < s.to), on = S < 0 ? null : sets[S]; sets.forEach(s => s.group.visible = s === on); rim.intensity = 10 + 8 * L.mid + tap * 4; heart.intensity = 0;
  const swing = Math.sin(t * 0.55) * 0.9, shake = inn(rise) * 0.1; camera.position.set(swing + noise(t * 20, 1) * shake, 1.0 + noise(t * 20, 2) * shake, 10.6); let aim = new T.Vector3(0, -0.15, 0);
  if (on) {
    const u = t - on.from * BAR, leave = ramp(bar, on.to - 0.14, on.to), first = S === 0; camera.position.z = mix(11.2, 10.2, out(ramp(t, on.from * BAR, on.to * BAR)));
    on.piles.forEach((p, i) => { const start = i * BEAT * (first ? 1.5 : 0.5), pace = first ? 1.1 : 0.55; let top = 0;
      for (let k = 0; k < p.count; k++) { const at = start + k / p.count * pace * (p.h / 3.0) + 0.05, e = clamp((u - at) / 0.22), y = -2.2 + (k + 0.5) * 0.105, fall = (1 - out(e)) * 3.2, gone = inn(leave) * (k % 2 ? 1 : -1) * 6; v3.set(p.x + gone + (e < 1 ? 0 : Math.sin(k * 1.7) * 0.012), y + fall, 0); s3.set(e > 0 ? (on.cols.length === 2 ? 1.5 : 1.15) : 0.0001, e > 0 ? 0.092 : 0.0001, e > 0 ? 1.15 : 0.0001); e3.set(0, Math.sin(k * 2.3) * 0.02 + gone * 0.2, 0); q0.setFromEuler(e3); m4.compose(v3, q0, s3); p.m.setMatrixAt(k, m4); if (e > 0) top = k + 1; }
      p.m.instanceMatrix.needsUpdate = true; const e = spring(u - start - pace * (p.h / 3.0) - 0.16, 2, 7), full = u > start + pace * (p.h / 3.0) + 0.1; p.g.visible = full && leave < 0.6; p.g.position.set(p.x, -2.2 + p.count * 0.105 + 0.52, 0.15); p.g.scale.setScalar(p.g.userData.size * clamp(e, 0.01, 1.3) * (p.mine ? 1 + tap * 0.05 : 1)); p.g.rotation.set(-0.05, -swing * 0.05, 0);
    });
    floor.visible = true;
  } else {
    floor.visible = false; const v = ramp(bar, END, 39.72), into = inn(v), turn = Math.pow(v, 1.7) * 6 + (t - END * BAR) * 0.8; blocks.forEach((m, i) => { const q = m.userData, come = back(ramp(bar, END + q.l * 0.12, END + 0.22 + q.l * 0.12)), a = q.a + turn, rr = q.r * (1 - into) * 1.12; m.position.set(Math.cos(a) * rr, 0.35 + q.y * (1 - into) * Math.cos(a * 0.5 + i), Math.sin(a) * rr * 0.8); m.scale.setScalar(q.s * come * mix(1.25, 0.35, into)); m.rotation.set(q.q.x * v * 3, q.q.y * v * 3 + t, q.q.z * v * 3); });
    heart.intensity = 6 + into * 60; camera.position.set(Math.sin(t) * 0.8 + noise(t * 22, 1) * shake, 0.9, mix(9.4, 7.4, into)); aim.set(0, 0.35, 0); look.bloom += into * 0.2; look.dark = bar > 39.73 ? 1 : 0;
  }
  blocks.forEach(m => m.visible = !on && bar < 39.73); camera.lookAt(aim); shoot(scene, camera, t);
  if (on) {
    const u = t - on.from * BAR, q = out(u / 0.3) * (1 - ramp(bar, on.to - 0.12, on.to)); pen.save(); pen.globalAlpha = q; pen.textAlign = 'center'; pen.textBaseline = 'middle'; pen.shadowColor = 'rgba(0,0,0,.7)'; pen.shadowBlur = 20; pen.font = '800 58px "Inter X"'; pen.fillStyle = TEXT; pen.fillText(on.title, W / 2, 0.085 * W + (1 - q) * 20); if (on.unit) { pen.font = '600 34px "Inter X"'; pen.fillStyle = SOFT; pen.fillText(on.unit, W / 2, 0.137 * W); }
    camera.updateMatrixWorld(); on.piles.forEach(p => { const v = new T.Vector3(p.x, -2.2, 0.62).project(camera), x = (v.x + 1) / 2 * W, y = (1 - v.y) / 2 * W + 46; pen.font = '800 40px "Inter X"'; pen.fillStyle = p.mine ? LIT : SOFT; pen.fillText(p.name, x, y); }); pen.restore();
  } else say('One block again.', {t: 0, at: 1});
  if (!on) say('Now ask for anything.', {t, at: 38.5 * BAR, till: 39.7 * BAR, y: 0.9, size: 66, lit: [3]});
}
