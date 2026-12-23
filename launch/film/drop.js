// Bars 16 to 24, the drop: 5.0. It watches, it listens, it cuts. One call, one encode, checked.
import { T, RoundedBoxGeometry, W, BEAT, BAR, clamp, mix, ramp, out, inn, io, expo, back, spring, hit, pulse, random, noise, steel, lit, label, frame, card, solid, Reel, look, say, shade, level, LIT, TEXT, SOFT, PASS, shoot, paper, env, envWarm, screen, gl, wide, tick } from './stage.js';

let scene, camera, data, sun, rimL, rimR, heart, five, shards = [], rings = [], watch, listens, cuts, ones, field, reels = [], slab, short, floor;
const words = ['Artificial', 'intelligence', 'is', 'changing', 'how', 'we', 'work', 'with', 'video'];
const two = (k = 1.3) => [paper({roughness: 0.35, envMapIntensity: 0.5}), lit(k)];
const FACES = d => [[d.plan.moves[2][2], 7.6], [d.plan.moves[3][2], 16.4], [d.plan.moves[5][2], 23.6], [d.plan.moves[6][2], 28.0]];

export async function make(d) {
  data = d; gl.localClippingEnabled = true; scene = new T.Scene(); scene.background = new T.Color('#060608'); scene.fog = new T.Fog('#060608', 12, 34); camera = new T.PerspectiveCamera(38, 1, 0.1, 90);
  sun = new T.DirectionalLight('#ffffff', 1.1); sun.position.set(3, 6, 9); sun.castShadow = true; sun.shadow.mapSize.set(1024, 1024); Object.assign(sun.shadow.camera, {left: -8, right: 8, top: 8, bottom: -8, far: 30}); sun.shadow.normalBias = 0.03; scene.add(sun);
  rimL = new T.PointLight('#ffd60a', 0, 24, 1.3); rimL.position.set(-6, 2, -3); rimR = new T.PointLight('#8fa0ff', 0, 24, 1.3); rimR.position.set(6, 1, -4); heart = new T.PointLight('#ffcf3a', 0, 20, 1.4); scene.add(rimL, rimR, heart);
  floor = new T.Mesh(new T.PlaneGeometry(120, 120), new T.MeshStandardMaterial({color: '#0b0b0f', metalness: 0.75, roughness: 0.3, envMap: env, envMapIntensity: 0.25})); floor.rotation.x = -Math.PI / 2; floor.position.y = -2.6; floor.receiveShadow = true; scene.add(floor);
  const r = random(11), geo = new RoundedBoxGeometry(1, 1, 1, 3, 0.09);
  // 5.0
  five = wide(solid('5.0', {depth: 0.34, bevel: 0.02, mat: two(1.5), track: -0.05}), 5.9); scene.add(five);
  for (let i = 0; i < 41; i++) { const m = new T.Mesh(geo, i % 5 ? steel({roughness: 0.25}) : lit(1.2)); const a = r() * 6.283, b = Math.acos(2 * r() - 1); m.userData = {dir: new T.Vector3(Math.sin(b) * Math.cos(a), Math.sin(b) * Math.sin(a) * 0.8, Math.cos(b)), v: 5 + r() * 10, spin: new T.Vector3(r() - 0.5, r() - 0.5, r() - 0.5).multiplyScalar(9), s: 0.18 + r() * 0.5}; scene.add(m); shards.push(m); }
  for (let i = 0; i < 4; i++) { const f = frame(2.4, 2.4, 0.05, 0.05, 0.4, lit(2.4, {transparent: true})); scene.add(f); rings.push(f); }
  // it watches: three pictures, and a frame that is on the next face on every beat
  watch = new T.Group(); FACES(d).forEach(([left, at], i) => { const reel = new Reel('talk', 921), p = card(4.8, 2.7, 0.12, reel.texture, 0.9); p.userData = {left, at, reel}; reels.push(p); watch.add(p); });
  watch.userData.frame = frame(2.7 * 9 / 16, 2.7, 0.06, 0.12, 0.12, lit(2.2)); watch.add(watch.userData.frame);
  watch.userData.text = wide(solid('IT WATCHES.', {depth: 0.34, mat: two()}), 4.35); watch.add(watch.userData.text); scene.add(watch);
  // the wide picture as three slabs: the outer two fall away
  slab = new T.Group(); const reel = new Reel('talk', 921); slab.userData.reel = reel; const left = d.plan.moves[5][2], w = 81 / 256, edges = [0, left, left + w, 1];
  slab.userData.parts = [0, 1, 2].map(i => { const a = edges[i], b = edges[i + 1], W0 = 6.4, H0 = 3.6, g = new T.BoxGeometry((b - a) * W0, H0, 0.16), uv = g.attributes.uv; for (let k = 16; k < 20; k++) uv.setX(k, mix(a, b, uv.getX(k))); const side = i === 1 ? lit(1.6) : steel(), m = new T.Mesh(g, [side, side, side, side, screen(reel.texture, i === 1 ? 1 : 0.55), side]); m.position.x = ((a + b) / 2 - 0.5) * W0; m.userData.x = m.position.x; slab.add(m); return m; });
  short = new Reel('short', 623); slab.userData.front = card(6.4 * w, 3.6, 0.02, short.texture, 1); slab.userData.front.position.set(slab.userData.parts[1].position.x, 0, 0.0815); slab.add(slab.userData.front); slab.userData.rim = frame(6.4 * w, 3.6, 0.05, 0.2, 0.05, lit(1)); slab.userData.rim.position.copy(slab.userData.front.position).setZ(0.02); slab.add(slab.userData.rim); scene.add(slab);
  // it listens: a floor of bars, and the words that come out of it
  field = new T.InstancedMesh(new RoundedBoxGeometry(0.2, 1, 0.2, 2, 0.04), new T.MeshStandardMaterial({color: '#ffffff', metalness: 0.7, roughness: 0.3, envMap: env, envMapIntensity: 0.8}), 44 * 30); field.instanceMatrix.setUsage(T.DynamicDrawUsage); field.setColorAt(0, new T.Color('#fff')); field.castShadow = false; field.frustumCulled = false; scene.add(field);
  listens = new T.Group(); listens.userData.text = wide(solid('IT LISTENS.', {depth: 0.34, mat: two()}), 4.5); listens.add(listens.userData.text);
  listens.userData.words = words.map(x => { const g = wide(solid(x, {depth: 0.3, mat: two()}), 3.7, 1.35); g.visible = false; listens.add(g); return g; }); scene.add(listens);
  // it cuts: the same letters twice, each kept on its own side of the cut
  cuts = new T.Group(); const n = new T.Vector3(0.42, 1, 0).normalize(); cuts.userData.n = n; cuts.userData.halves = [1, -1].map(s => { const plane = new T.Plane(n.clone().multiplyScalar(s), 0), g = wide(solid('IT CUTS.', {depth: 0.4, mat: [paper({clippingPlanes: [plane], side: T.DoubleSide, roughness: 0.35, envMapIntensity: 0.5}), lit(1.3, {clippingPlanes: [plane], side: T.DoubleSide})]}), 4.7); g.userData.plane = plane; g.userData.s = s; cuts.add(g); return g; });
  cuts.userData.blade = new T.Mesh(new T.PlaneGeometry(40, 0.05), new T.MeshBasicMaterial({color: new T.Color('#fff3b0').multiplyScalar(5), transparent: true, blending: T.AdditiveBlending, depthWrite: false, side: T.DoubleSide})); cuts.add(cuts.userData.blade);
  cuts.userData.strip = d.plan.kept.map(([a, b]) => { const m = new T.Mesh(new RoundedBoxGeometry(1, 0.34, 0.2, 3, 0.06), lit(1.2)); m.userData = {a, b}; cuts.add(m); return m; });
  const kept = d.plan.kept; cuts.userData.gaps = [[0, kept[0][0]], ...kept.slice(1).map((k, i) => [kept[i][1], k[0]])].map(([a, b]) => { const m = new T.Mesh(new RoundedBoxGeometry(1, 0.34, 0.2, 3, 0.06), steel()); m.userData = {a, b}; cuts.add(m); return m; }); scene.add(cuts);
  // one, one, one
  ones = new T.Group(); ones.userData.lines = ['ONE CALL.', 'ONE ENCODE.', 'CHECKED.'].map((x, i) => { const g = wide(solid(x, {depth: 0.34, mat: two()}), 5.35, 0.84); ones.add(g); return g; }); ones.userData.tick = tick(1.0); ones.add(ones.userData.tick); scene.add(ones);
}

const show = (...on) => { for (const g of [five, watch, slab, field, listens, cuts, ones]) g.visible = on.includes(g); const s = on.includes(five); shards.forEach(x => x.visible = s); rings.forEach(x => x.visible = s); };
const m4 = new T.Matrix4(), q0 = new T.Quaternion(), v3 = new T.Vector3(), s3 = new T.Vector3(), tint = new T.Color();

export async function draw(t) {
  const bar = t / BAR, L = level(t), b = Math.floor(bar), beat = (bar - b) * 4, since = (bar - b) * BAR, kick = pulse(t, BAR, 0.4), snare = pulse(t - 2 * BEAT, BAR, 0.3), jolt = Math.max(kick, snare * 0.8);
  look.bloom = 0.36 + L.mid * 0.03; look.edge = 1.0; look.split = 0.003 + jolt * 0.012; look.flash = 0; look.dark = 0; look.vignette = 0.95; look.zoom = 0; look.twist = 0;
  const shake = jolt * 0.09 + L.low * 0.03, sx = noise(t * 26, 1) * shake, sy = noise(t * 26, 2) * shake;
  rimL.intensity = 26 * (0.75 + L.mid * 0.25); rimR.intensity = 30; heart.intensity = 0; sun.intensity = 2.3; floor.visible = true; floor.position.y = -2.6; camera.fov = 38; camera.up.set(0, 1, 0);
  const look3 = (x, y, z, a = 0, b2 = 0, c = 0) => { camera.position.set(x + sx, y + sy, z); camera.lookAt(a, b2, c); };

  if (bar < 18) {
    show(five); const u = t - 16 * BAR; look.flash = hit(t, 16 * BAR, 0.2) * 0.95; look.split += hit(t, 16 * BAR, 0.6) * 0.04; look.zoom = hit(t, 16 * BAR, 0.5) * 0.5;
    const land = spring(u, 1.5, 4.2), wob = 1 + L.mid * 0.05; five.scale.setScalar(five.userData.size * mix(2.6, 1, clamp(land, 0, 1.2)) * wob); five.rotation.set(Math.sin(u * 0.9) * 0.05, 0, 0); five.position.set(0, 0.15, 0);
    five.userData.letters.forEach((g, i) => { g.position.z = Math.sin(t / BEAT * Math.PI * 2 + i * 1.3) * 0.05 * L.mid; g.material[1].emissiveIntensity = 1.5 + L.mid * 0.35; });
    shards.forEach(m => { const d = m.userData, far = d.v * (1 - Math.exp(-u * 1.5)) * 0.9 + u * 0.35; m.position.copy(d.dir).multiplyScalar(1.2 + far); m.position.z -= 1.5; m.rotation.set(d.spin.x * u * Math.exp(-u * 0.35), d.spin.y * u * Math.exp(-u * 0.35), d.spin.z * u * Math.exp(-u * 0.35)); m.scale.setScalar(d.s * (1 + jolt * 0.25)); });
    rings.forEach((f, i) => { const at = [0, 2, 4, 6][i] * BEAT, k = u - at; f.visible = k >= 0 && k < 1.1; const e = expo(k / 1.1); f.scale.setScalar(0.6 + e * 7); f.position.z = -0.6; f.userData.mesh.material.opacity = 1 - e; f.userData.mesh.material.emissiveIntensity = 3 * (1 - e); f.rotation.z = i % 2 ? 0.2 : -0.1; });
    heart.position.set(0, 0, 2.5); heart.intensity = 2.5 + L.mid + hit(t, 16 * BAR, 0.5) * 60;
    // four looks at it, one every half bar
    const cam = Math.floor(u / (2 * BEAT)), v = (u % (2 * BEAT)) / (2 * BEAT);
    if (cam === 0) look3(mix(0.6, 0, out(v)), mix(0.2, 0, v), mix(6.5, 10.2, out(v)), 0, 0.05); else if (cam === 1) look3(mix(-6.2, -5.2, v), -1.9, mix(6.0, 6.8, v), 0.2, 0.35); else if (cam === 2) { look3(mix(4.2, 5.4, v), mix(3.8, 3.2, v), mix(6.4, 7.2, v), 0, 0.1); } else look3(mix(0.8, -0.8, v), mix(-0.4, 0.3, v), mix(10.4, 8.6, inn(v)), 0, 0.1);
  } else if (bar < 19) {
    show(watch); floor.visible = false; const k = Math.min(3, Math.floor(beat)), f = beat - k; await Promise.all(reels.map((p, i) => p.userData.reel.show(p.userData.at + since)));
    const spot = i => new T.Vector3((i - 1.5) * 5.4, i % 2 ? 0.95 : 0.35, i % 2 ? -0.7 : 0);
    reels.forEach((p, i) => { p.position.copy(spot(i)); p.rotation.y = (1.5 - i) * 0.05; p.material.color.setScalar(i === k ? mix(0.55, 1, out(clamp(f / 0.6))) : 0.55); });
    const go = back(clamp(f / 0.3)), a = k ? spot(k - 1) : spot(0).add(new T.Vector3(-4, 0, 0)), z = spot(k), fx = i => (reels[i].userData.left + 81 / 512 - 0.5) * 4.8, F = watch.userData.frame;
    F.position.set(mix(a.x + (k ? fx(k - 1) : 0), z.x + fx(k), go), mix(a.y, z.y, go), mix(a.z, z.z, go) + 0.1); F.scale.setScalar(1 + (1 - clamp(f / 0.3)) * 0.25); F.userData.mesh.material.emissiveIntensity = 1.9 + pulse(t, BEAT, 0.25) * 0.7;
    const cx = mix(a.x * 1 + (k ? fx(k - 1) : 0), z.x + fx(k), out(clamp(f / 0.45))); const T3 = watch.userData.text; T3.position.set(cx, -1.62, 1.6); T3.rotation.set(-0.12, Math.sin(t * 2) * 0.05, 0); T3.scale.setScalar(T3.userData.size * (1 + pulse(t, BEAT, 0.2) * 0.06));
    look3(cx, -0.1, 8.6, cx, -0.18); look.zoom = pulse(t, BEAT, 0.2) * 0.12;
  } else if (bar < 20) {
    show(slab); const P = slab.userData.parts, F = slab.userData.front, S = 22.95; await slab.userData.reel.show(S + since); await short.show(14.33 + since);
    const split = ramp(beat, 1, 3.2), fall = Math.max(0, since - BEAT), close = out(ramp(beat, 1.2, 2.6)); P[0].position.set(P[0].userData.x - fall * 1.6, -fall * fall * 4.2, fall * 0.9); P[0].rotation.set(fall * 0.8, -fall * 1.5, fall * 0.9); P[2].position.set(P[2].userData.x + fall * 1.6, -fall * fall * 4.6, fall * 1.1); P[2].rotation.set(fall * 0.7, fall * 1.4, -fall * 1.0);
    F.material.color.setScalar(ramp(beat, 1, 1.25)); F.visible = beat > 1; slab.rotation.set(0, mix(-0.42, 0.24, io(beat / 4)), 0); slab.position.set(-P[1].userData.x * close, 0.05, 0); slab.scale.setScalar(1 + close * 0.42 + jolt * 0.02); P[1].material[0].emissiveIntensity = 1 + L.mid + hit(t, 19 * BAR + BEAT, 0.4) * 4; slab.userData.rim.userData.mesh.material.emissiveIntensity = 1 + L.mid + hit(t, 19 * BAR + BEAT, 0.4) * 4; slab.userData.rim.visible = beat > 1; look.flash = hit(t, 19 * BAR + BEAT, 0.16) * 0.25;
    look3(mix(1.2, 0, close), mix(0.3, 0.05, close), mix(9.4, 8.9, close), 0, 0); floor.position.y = -3.4;
  } else if (bar < 22) {
    show(field, listens); const u = t - 20 * BAR, k = L.low * 1.3 + 0.15; floor.visible = false;
    let n = 0; for (let z = 0; z < 30; z++) for (let x = 0; x < 44; x++) {
      const px = (x - 21.5) * 0.36, pz = (z - 22) * 0.42, d = Math.hypot(px, pz * 0.8), wave = Math.max(0, Math.sin(d * 1.5 - t / BEAT * Math.PI * 1.0)), h = 0.08 + wave * wave * (0.35 + 2.1 * k) * Math.exp(-d * 0.075) + L.high * 0.35 * (((x * 73 + z * 151) % 17) / 17);
      v3.set(px, -2.4 + h / 2, pz); s3.set(1, h, 1); m4.compose(v3, q0, s3); field.setMatrixAt(n, m4); const g = clamp(h / 1.7); tint.setRGB(mix(0.05, 1.15, g * g), mix(0.05, 0.82, g * g), mix(0.065, 0.02, g)); field.setColorAt(n, tint); n++;
    } field.instanceMatrix.needsUpdate = true; field.instanceColor.needsUpdate = true;
    const T3 = listens.userData.text, first = bar < 20.74; T3.visible = first; if (first) { T3.position.set(0, mix(-3, 0.5, back(clamp(since / 0.3))), 0.6); T3.rotation.set(-0.08, Math.sin(t * 1.7) * 0.12, 0); T3.scale.setScalar(T3.userData.size * (1 + jolt * 0.07)); }
    listens.userData.words.forEach((g, i) => { const w = data.words[12 + i], at = 21 * BAR - 0.02 + (w[1] - 16.35 + 0.0) * 0.72 * (i < 2 ? 0 : 1) - (i < 2 ? (2 - i) * BEAT / 2 : 0), next = i + 1 < 9 ? 21 * BAR - 0.02 + (data.words[13 + i][1] - 16.35) * 0.72 * (i + 1 < 2 ? 0 : 1) - (i + 1 < 2 ? BEAT / 2 : 0) : 1e9; g.visible = t >= at && t < next; if (!g.visible) return; const e = back(clamp((t - at) / 0.16)); g.scale.setScalar(g.userData.size * mix(0.3, 1, e)); g.position.set(0, 0.45 + (1 - e) * -0.8, 1.2 + Math.min(0.35, (t - at) * 0.8)); g.rotation.set(-0.06, noise(i * 3.3, 4) * 0.5, noise(i * 5.1, 2) * 0.12); });
    heart.position.set(0, -1, 1.5); heart.intensity = 3 + 12 * L.low; look3(Math.sin(u * 0.5) * 1.6, 0.55 + Math.sin(u * 0.8) * 0.25, 7.6, 0, -0.1);
  } else if (bar < 23) {
    show(cuts); floor.position.y = -3.2; const at = 22 * BAR + 1.5 * BEAT, c = t - at, apart = c < 0 ? 0 : expo(c / 0.5) * 0.6 + c * 0.07, n = cuts.userData.n, along = new T.Vector3(-n.y, n.x, 0);
    const hold = 0.55; cuts.userData.halves.forEach(g => { const s = g.userData.s; g.position.copy(n).multiplyScalar(apart * s * 0.5).addScaledVector(along, apart * s * -0.75); g.position.y += hold; g.rotation.set(0, 0, 0); g.scale.setScalar(g.userData.size * (1 + jolt * 0.04)); g.userData.plane.constant = -(n.y * hold + apart * s * 0.5) * s; });
    const blade = cuts.userData.blade; blade.position.set(0, hold, 0.7); blade.rotation.z = Math.atan2(along.y, along.x); const go = ramp(t, at - 0.09, at + 0.02); blade.visible = go > 0 && c < 0.5; blade.scale.set(go, c < 0 ? 1 : 1 + hit(t, at, 0.2) * 5, 1); blade.material.opacity = c < 0 ? 1 : hit(t, at, 0.22); look.flash = hit(t, at, 0.13) * 0.4; look.split += hit(t, at, 0.4) * 0.03;
    // the pauses go, one on every half beat
    const S = data.seconds, wide = 6.6, gone = cuts.userData.gaps.map((m, i) => out(clamp((t - at - (i + 1) * BEAT / 2.6) / 0.14))); let shift = 0; const all = [...cuts.userData.gaps.map((m, i) => ({m, a: m.userData.a, b: m.userData.b, k: 1 - gone[i]})), ...cuts.userData.strip.map(m => ({m, a: m.userData.a, b: m.userData.b, k: 1}))].sort((p, q) => p.a - q.a), total = all.reduce((p, q) => p + (q.b - q.a) * q.k, 0);
    for (const q of all) { const w = (q.b - q.a) * q.k / S * wide; q.m.visible = q.k > 0.02; q.m.scale.x = Math.max(0.001, w - 0.03); q.m.position.set((shift - total / 2) / S * wide + w / 2, -1.45, 0.8); shift += (q.b - q.a) * q.k; if (q.m.material.emissive) q.m.material.emissiveIntensity = q.m.material.emissive.g > 0 ? 0.9 + L.mid * 0.6 : 0; }
    look3(Math.sin(t * 0.9) * 0.9, 0.35, 8.4, 0, -0.1); camera.rotation.z += -0.04 + 0.03 * ramp(beat, 0, 4);
  } else {
    show(ones); floor.position.y = -3.4; ones.userData.lines.forEach((g, i) => { const k = since - i * BEAT, e = spring(k, 2.4, 9); g.visible = k >= 0; g.position.set(i === 2 ? 0.5 : 0, 1.42 - i * 1.4, mix(5, 0, clamp(e, 0, 1.3))); g.rotation.set(-0.05, mix(0.5, 0, clamp(e, 0, 1.2)) + Math.sin(t + i) * 0.03, 0); });
    const tk = ones.userData.tick, c = spring(since - 2.5 * BEAT, 2.4, 9); tk.visible = since > 2.5 * BEAT; tk.position.set(-2.12, -1.36, 0.1); tk.scale.setScalar(1.15 * clamp(c, 0, 1.4)); tk.rotation.set(0, (1 - clamp(c)) * -2, 0);
    look.flash = [0, 1, 2].reduce((p, i) => Math.max(p, hit(t, 23 * BAR + i * BEAT, 0.12) * 0.18), 0); look3(0, 0.1, 8.6, 0, 0); camera.position.z -= since * 0.25; look.dark = ramp(beat, 3.4, 3.75);
  }
  shoot(scene, camera, t);
}
