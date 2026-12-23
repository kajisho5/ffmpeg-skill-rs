// Bars 48 to the end: the mark, the three short sentences, and the one line to type.
import { T, RoundedBoxGeometry, W, BEAT, BAR, clamp, mix, ramp, out, inn, io, expo, back, spring, hit, pulse, random, noise, steel, lit, frame, solid, look, say, shade, level, LIT, TEXT, SOFT, shoot, paper, env, wide, pen } from './stage.js';

let scene, camera, mark, name, bits = [], sun, warm, floor;
export async function make() {
  scene = new T.Scene(); scene.background = new T.Color('#08080a'); scene.fog = new T.Fog('#08080a', 9, 30); camera = new T.PerspectiveCamera(33, 1, 0.1, 60);
  sun = new T.DirectionalLight('#fff8e6', 1.9); sun.position.set(-3, 5, 8); scene.add(sun); warm = new T.PointLight('#ffd60a', 0, 16, 1.5); warm.position.set(0, 0.6, 1.6); scene.add(warm);
  floor = new T.Mesh(new T.PlaneGeometry(90, 90), new T.MeshStandardMaterial({color: '#0c0c10', metalness: 0.75, roughness: 0.32, envMap: env, envMapIntensity: 0.3})); floor.rotation.x = -Math.PI / 2; floor.position.y = -1.95; scene.add(floor);
  mark = new T.Group(); const f = frame(0.98, 1.2, 0.17, 0.34, 0.2, lit(0.9)), bar = new T.Mesh(new RoundedBoxGeometry(0.5, 0.15, 0.34, 4, 0.07), lit(0.9)); bar.position.set(0, -0.26, 0); mark.add(f, bar); mark.userData = {f, bar}; scene.add(mark);
  name = wide(solid('ffmpeg-skill', {depth: 0.2, mat: [paper({roughness: 0.35}), steel({color: '#6a6a78'})]}), 3.5); scene.add(name);
  const r = random(23); for (let i = 0; i < 41; i++) { const m = new T.Mesh(new RoundedBoxGeometry(1, 1, 1, 2, 0.1), steel({roughness: 0.3})); const a = r() * 6.283, y = r() * 2 - 1, q = Math.sqrt(1 - y * y); m.userData = {d: new T.Vector3(Math.cos(a) * q, y, Math.sin(a) * q), far: 5 + r() * 6, s: 0.12 + r() * 0.2, w: r() * 0.35, q: r() * 6}; scene.add(m); bits.push(m); }
}
// the song's last hit
const LAST = 89.2;
const BARS = [['It ', 'watches.'], ['It ', 'listens.'], ['It ', 'cuts.']];
export async function draw(t) {
  const u = t - 48 * BAR, L = level(t); look.bloom = 0.34; look.edge = 1.0; look.split = 0.0015 + hit(t, 48 * BAR, 0.5) * 0.02; look.flash = hit(t, 48 * BAR, 0.25) * 0.4 + hit(t, LAST, 0.3) * 0.32; look.vignette = 0.9; look.zoom = hit(t, 48 * BAR, 0.6) * 0.2 + hit(t, LAST, 0.5) * 0.16; look.twist = 0; look.dark = io(ramp(t, LAST + 0.12, 89.93));
  const c = spring(u, 1.1, 4.5); mark.scale.setScalar(1.15 * mix(1.7, 1, clamp(c, 0, 1.15))); mark.position.set(0, 1.12, 0); mark.rotation.set(0, mix(1.6, 0, clamp(c, 0, 1.1)) + Math.sin(u * 0.8) * 0.22, 0); for (const m of [mark.userData.f.userData.mesh, mark.userData.bar]) m.material.emissiveIntensity = 0.6 + hit(t, 48 * BAR, 0.8) * 2.4 + L.low * 0.4 + inn(ramp(t, 51 * BAR, LAST)) * 0.8 + hit(t, LAST, 0.5) * 2.2;
  const n = spring(u - 0.25, 1.2, 5); name.visible = u > 0.25; name.position.set(0, mix(-1.4, -0.18, clamp(n, 0, 1.1)), 0.1); name.rotation.set(-0.04, Math.sin(u * 0.8) * 0.08, 0);
  bits.forEach(m => { const q = m.userData, e = io(ramp(u, q.w, q.w + 0.55)); m.visible = e < 0.99; m.position.copy(q.d).multiplyScalar(q.far * (1 - e)); m.position.y += 1.12 * e; m.scale.setScalar(q.s * (1 - e * 0.7)); m.rotation.set(q.q + t * 5, t * 4, 0); });
  warm.intensity = 5 + hit(t, 48 * BAR, 0.9) * 50 + inn(ramp(t, 51 * BAR, LAST)) * 14 + hit(t, LAST, 0.6) * 40; camera.position.set(Math.sin(u * 0.3) * 0.25, 0.35, mix(8.9, 8.2, ramp(u, 0, 7.6))); camera.lookAt(0, -0.12, 0);
  shoot(scene, camera, t);
  // the three sentences, a word lit in each
  pen.save(); pen.font = '800 60px "Inter X"'; pen.textBaseline = 'middle'; const w = BARS.map(([a, b]) => pen.measureText(a + b).width), gap = 26, all = w.reduce((p, q) => p + q, 0) + gap * 2; let x = (W - all) / 2; const y = 0.735 * W;
  BARS.forEach(([a, b], i) => { const q = out((u - (0.95 + i * 2 * BEAT)) / 0.25), on = 1 - 0.0 * ramp(u, 0, 1); if (q > 0) { pen.globalAlpha = q * (1 - look.dark); pen.shadowBlur = 0; pen.fillStyle = TEXT; pen.fillText(a, x, y + (1 - q) * 24); pen.fillStyle = LIT; pen.shadowColor = 'rgba(255,200,0,.5)'; pen.shadowBlur = 26; pen.fillText(b, x + pen.measureText(a).width, y + (1 - q) * 24); } x += w[i] + gap; }); pen.restore();
  const at = 0.95 + 6 * BEAT, q = out((u - at) / 0.3); if (q > 0) { const line = 'npx ffmpeg-skill setup', k = Math.floor(ramp(u, at + 0.2, at + 1.35) * line.length + 0.001); pen.save(); pen.globalAlpha = q * (1 - look.dark); pen.font = '700 44px "Mono X"'; pen.textBaseline = 'middle'; const lw = pen.measureText('$ ' + line).width, lx = (W - lw) / 2, ly = 0.845 * W; pen.fillStyle = 'rgba(30,30,38,.96)'; pen.beginPath(); pen.roundRect(lx - 40, ly - 48, lw + 80, 96, 22); pen.fill(); pen.strokeStyle = 'rgba(255,214,10,.55)'; pen.lineWidth = 2.5; pen.stroke(); pen.fillStyle = SOFT; pen.fillText('$', lx, ly + 2); pen.fillStyle = TEXT; const a = pen.measureText('$ ').width; pen.fillText(line.slice(0, k), lx + a, ly + 2); if (k < line.length || u % 0.86 < 0.43) { pen.fillStyle = LIT; pen.fillRect(lx + a + pen.measureText(line.slice(0, k)).width + 4, ly - 25, 20, 50); } pen.restore(); }
  const z = out((u - at - 1.5) / 0.4); if (z > 0) { pen.save(); pen.globalAlpha = z * (1 - look.dark); pen.font = '600 33px "Inter X"'; pen.textAlign = 'center'; pen.textBaseline = 'middle'; pen.fillStyle = SOFT; pen.fillText('Free and open source. Runs on your machine.', W / 2, 0.935 * W); pen.restore(); }
}
