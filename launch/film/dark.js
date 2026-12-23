// Bars 0 to 16: forty-one tools in the dark; what if one of them could see and hear; they become one.
import { T, RoundedBoxGeometry, BEAT, BAR, clamp, mix, ramp, out, inn, io, expo, back, spring, hit, pulse, random, noise, steel, lit, label, frame, card, solid, Reel, look, say, shade, level, LIT, TEXT, SOFT, shoot, paper, env, music } from './stage.js';

const NAMES = 'cut fit caption loudness join overlay audio export color silence render check probe look graphics speedramp stabilize multicam batch broll scenes sync freeze redact loop reverse denoise crop pad grid insert metadata waveform sequence deinterlace straighten sphere background proxy cropdetect report verify'.split(' ').slice(0, 42).filter(n => n !== 'cropdetect').concat('cropdetect').slice(0, 41);
const HOPS = ['probe', 'cut', 'probe', 'fit', 'look', 'caption', 'check', 'loudness', 'probe', 'export', 'check', 'look'];
let scene, camera, blocks = [], key, fill, eye, plane, talk, bars = [], arcs, heart, side, dust, veil, talkData, words3 = [], line;

export async function make(data) {
  talkData = data; scene = new T.Scene(); scene.background = new T.Color('#050507'); scene.fog = new T.FogExp2('#050507', 0.055);
  camera = new T.PerspectiveCamera(34, 1, 0.1, 80);
  const geo = new RoundedBoxGeometry(1, 1, 1, 4, 0.09), r = random(7);
  NAMES.forEach((name, i) => {
    const slot = i >= 24 ? i + 1 : i, x = (slot % 6 - 2.5) * 1.16, z = (Math.floor(slot / 6) - 3) * 1.16, h = 0.55 + r() * 0.9;
    const g = new T.Group(), body = new T.Mesh(geo, steel({roughness: 0.28 + r() * 0.2})); body.scale.set(1, h, 1); body.castShadow = body.receiveShadow = true; g.add(body);
    const t = label(name, {px: 74, w: 512, h: 128}), m = new T.MeshBasicMaterial({map: t, transparent: true, blending: T.AdditiveBlending, depthWrite: false, color: '#555560'});
    const top = new T.Mesh(new T.PlaneGeometry(0.9, 0.225), m); top.rotation.x = -Math.PI / 2; top.position.y = h / 2 + 0.004; g.add(top);
    const front = new T.Mesh(new T.PlaneGeometry(0.9, 0.225), m); front.position.set(0, h / 2 - 0.2, 0.504); g.add(front);
    const rim = frame(0.8, 0.8, 0.035, 0.02, 0.09, lit(0, {color: '#000000'})); rim.rotation.x = -Math.PI / 2; rim.position.y = h / 2 + 0.004; g.add(rim);
    g.position.set(x, h / 2, z); scene.add(g);
    blocks.push({name, g, body, label: m, rim: rim.userData.mesh.material, home: new T.Vector3(x, h / 2, z), h, r: r(), r2: r(), spin: new T.Vector3(r() - 0.5, r() - 0.5, r() - 0.5), phase: r() * 6.28});
  });
  const floor = new T.Mesh(new T.PlaneGeometry(80, 80), new T.MeshStandardMaterial({color: '#0c0c10', metalness: 0.6, roughness: 0.42, envMap: env, envMapIntensity: 0.15})); floor.rotation.x = -Math.PI / 2; floor.receiveShadow = true; scene.add(floor); scene.userData.floor = floor;
  key = new T.SpotLight('#fff1cf', 0, 40, 0.42, 0.7, 1.4); key.castShadow = true; key.shadow.mapSize.set(1024, 1024); key.shadow.bias = -0.0004; key.shadow.normalBias = 0.02; scene.add(key, key.target);
  fill = new T.DirectionalLight('#7a86ff', 0.12); fill.position.set(-6, 5, -4); scene.add(fill);
  // the light that jumps from tool to tool
  arcs = new T.PointLight('#ffd60a', 0, 5, 1.8); scene.add(arcs);
  heart = new T.PointLight('#ffcf3a', 0, 14, 1.6); scene.add(heart); side = new T.DirectionalLight('#dfe6ff', 0); side.position.set(4, 6, 8); scene.add(side);
  const N = 420, p = new Float32Array(N * 3); for (let i = 0; i < N; i++) p.set([(r() - 0.5) * 16, r() * 7, (r() - 0.5) * 16], i * 3);
  dust = new T.Points(new T.BufferGeometry().setAttribute('position', new T.BufferAttribute(p, 3)), new T.PointsMaterial({color: '#ffe9a8', size: 0.02, transparent: true, opacity: 0.35, depthWrite: false})); scene.add(dust);
  // the eye: a wide picture, and the frame that finds the face in it
  talk = new Reel('talk', 921); eye = new T.Group(); plane = card(5.2, 2.925, 0.14, talk.texture, 0); eye.add(plane);
  const f = frame(2.925 * 9 / 16, 2.925, 0.05, 0.09, 0.12); f.position.z = 0.06; eye.add(f); eye.userData.frame = f;
  const bright = card(2.925 * 9 / 16, 2.925, 0.12, talk.texture, 0); bright.position.z = 0.012; bright.userData.uv = bright.geometry.attributes.uv.clone(); eye.add(bright); eye.userData.bright = bright; scene.add(eye);
  // the ear: a row of bars as loud as the voice
  const bg = new RoundedBoxGeometry(0.055, 1, 0.055, 2, 0.02); for (let i = 0; i < 84; i++) { const b = new T.Mesh(bg, lit(0.2, {color: '#f4f4f5', emissive: '#ffffff'})); b.visible = false; scene.add(b); bars.push(b); }
}

// where the frame's left edge is, as a part of the free width, the way the program framed it (its third piece)
const FREE = 1 - 81 / 256, FACE = () => talkData.plan.moves[2][2] / FREE;

export async function draw(t) {
  const bar = t / BAR, L = level(t); look.bloom = 0.5; look.edge = 0.85; look.split = 0.002; look.vignette = 1.05; look.dark = 1 - out(ramp(t, -0.25, 1.1)); look.flash = 0; look.zoom = 0; look.twist = 0;
  // ---- the camera: along the names, then up, then into the eye
  const a = io(ramp(bar, 0, 4.6)), b = io(ramp(bar, 4.4, 8.2)), c = io(ramp(bar, 11.6, 13.4)), d = inn(ramp(bar, 13, 15.6));
  const from = new T.Vector3(mix(-3.4, 2.1, a), mix(1.5, 2.6, a), mix(5.2, 6.2, a)), at = new T.Vector3(mix(-2.2, 0.4, a), 0.65, mix(0.6, 0, a));
  from.lerp(new T.Vector3(0, 5.6, 10.2), b); at.lerp(new T.Vector3(0, 0.6, -0.4), b);
  const e8 = io(ramp(bar, 7.6, 8.8)); from.lerp(new T.Vector3(0, 3.0, 10.4), e8); at.lerp(new T.Vector3(0, 2.75, 0), e8);
  from.lerp(new T.Vector3(Math.sin(t * 0.5) * 1.2, 3.4, 11.4), c); at.lerp(new T.Vector3(0, 2.3, 0), c);
  const shake = d * 0.12 + hit(t, 15.5 * BAR, 0.2) * 0; from.x += noise(t * 9, 1) * shake; from.y += noise(t * 9, 2) * shake; from.multiplyScalar(1 - d * 0.18);
  camera.position.copy(from); camera.fov = mix(34, 27, d); camera.lookAt(at); camera.rotation.z += noise(t * 0.4, 5) * 0.012 + d * Math.sin(t * 11) * 0.012; camera.updateProjectionMatrix();

  // ---- the lamp that wanders over the names, and goes out when it cannot see, then when it cannot hear
  const blind = 1 - ramp(bar, 5.05, 5.5) * 0.72, deaf = 1 - ramp(bar, 6.6, 7.1);
  key.intensity = 260 * blind * deaf + 40 * c * (1 - ramp(bar, 15.3, 15.5)); key.position.set(mix(-5, 5, io(ramp(bar, 0, 5))), 8, 4.5 + Math.sin(t * 0.4)); key.target.position.set(mix(-2.6, 1.6, io(ramp(bar, 0, 5))), 0, mix(1.6, -0.4, a));
  fill.intensity = 0.2 * blind * deaf + 0.5 * c;

  // ---- a yellow light goes from tool to tool on every beat
  const start = 2.5 * BAR, k = Math.floor((t - start) / BEAT), going = t >= start && k < HOPS.length;
  arcs.intensity = 0;
  for (const q of blocks) q.on = 0;
  if (t >= start) HOPS.forEach((n, i) => { const at = start + i * BEAT; if (t >= at) { const q = blocks.find(x => x.name === n); q.on = Math.max(q.on, i === k ? 1 : hit(t, at + BEAT, 0.7)); } });
  if (going) {
    const p = blocks.find(x => x.name === HOPS[k]), n = blocks.find(x => x.name === HOPS[k + 1]) || p, f = io(ramp((t - start) / BEAT % 1, 0.55, 1));
    arcs.position.set(mix(p.home.x, n.home.x, f), Math.max(p.h, n.h) + 0.55 + Math.sin(f * Math.PI) * 0.9, mix(p.home.z, n.home.z, f)); arcs.intensity = 9;
  }
  // ---- the forty-one: at home, then off the ground, then round and round, then one
  const lift = io(ramp(bar, 11.8, 13.2)), whirl = ramp(bar, 12, 15.5), into = inn(ramp(bar, 14.2, 15.48)), turn = Math.pow(whirl, 2.2) * 13;
  const quake = ramp(bar, 11, 12) * (1 - lift) * 0.03;
  blocks.forEach((q, i) => {
    const ang = i * 2.39996 + turn * (0.7 + q.r * 0.5), rad = mix(1.5 + Math.sqrt(i) * 0.5, 0.0, into), y = 2.3 + (q.r2 - 0.5) * mix(4.6, 0, into) * (0.5 + 0.5 * Math.cos(ang * 0.5 + q.phase));
    const w = new T.Vector3(Math.cos(ang) * rad, y, Math.sin(ang) * rad * 0.75);
    q.g.position.copy(q.home).lerp(w, lift); q.g.position.y += Math.sin(t * 0.9 + q.phase) * 0.012 + noise(t * 14, i) * quake;
    q.g.rotation.set(q.spin.x * turn * 1.1 * lift, q.spin.y * turn * 1.3 * lift, q.spin.z * turn * 1.1 * lift); q.g.scale.setScalar(mix(1, 0.62, lift) * mix(1, 0.05, into)); q.g.visible = bar < 15.5;
    const glow = Math.max(q.on, into); q.label.color.setRGB(mix(0.2, 1.5, glow), mix(0.2, 1.25, glow), mix(0.22, 0.06, glow)); q.label.color.multiplyScalar(mix(1, 0.12, (1 - deaf) * (1 - c)) * mix(1, 0.5, (1 - blind) * (1 - c)));
    q.rim.emissive.set('#ffc400'); q.rim.emissiveIntensity = glow * 2.6;
  });
  scene.userData.floor.visible = lift < 0.98; scene.userData.floor.material.opacity = 1;
  scene.userData.floor.position.y = -lift * 3;
  heart.intensity = 60 * lift * (0.3 + whirl * 1.4) * (1 - ramp(bar, 15.45, 15.5)) + into * 120 * (bar < 15.5 ? 1 : 0); heart.position.set(0, 2.3, 0); side.intensity = 5 * lift * (1 - ramp(bar, 15.45, 15.5));
  dust.rotation.y = t * 0.03; dust.material.opacity = 0.35 * (blind * deaf * 0.8 + 0.2) + 0.3 * whirl;

  // ---- the eye
  const open = bar >= 8 && bar < 12.6; eye.visible = open;
  if (open) {
    const s = 0.6 + (bar - 8) * BAR, src = clamp(mix(4.9, 4.9 + (bar - 8) * BAR, 1)); // from "good morning" on
    const time = 7.4 + (bar - 8) * BAR * 0.98; await talk.show(time > 14.9 ? 14.9 : time);
    const grow = expo(ramp(bar, 8.0, 8.5)), wide = io(ramp(bar, 8.5, 9.2)), leave = io(ramp(bar, 12, 12.6));
    // it looks for the face: left, right, there
    const seek = bar < 9.2 ? 0.02 : bar < 9.5 ? mix(0.02, 0.9, io(ramp(bar, 9.2, 9.5))) : bar < 9.75 ? mix(0.9, 0.12, io(ramp(bar, 9.5, 9.75))) : mix(0.12, FACE(), back(ramp(bar, 9.75, 10)));
    const w = 5.2 * 81 / 256, x = (seek - 0.5) * (5.2 - w), found = expo(ramp(bar, 9.9, 10.15));
    eye.position.set(0, 3.15 + Math.sin(t) * 0.03, 1.4); eye.scale.setScalar(mix(0.001, 1, grow) * mix(1, 0.2, leave)); eye.rotation.set(0, mix(-0.5, 0, wide) + Math.sin(t * 0.6) * 0.05, 0);
    plane.material.color.setScalar(wide * mix(0.42, 0.16, found)); eye.userData.frame.position.x = x; eye.userData.frame.userData.mesh.material.emissiveIntensity = 1.6 + hit(t, 10 * BAR, 0.4) * 4;
    const b = eye.userData.bright, u = b.userData.uv, v = b.geometry.attributes.uv; for (let i = 0; i < v.count; i++) v.setX(i, seek * FREE + u.getX(i) * 81 / 256); v.needsUpdate = true; b.position.x = x; b.material.color.setScalar(found * 0.95 + (1 - found) * wide * 0.5);
    look.flash = hit(t, 10 * BAR, 0.18) * 0.12;
  }
  // ---- the ear
  const ear = bar >= 10 && bar < 12.6, now = 7.4 + (bar - 8) * BAR * 0.98;
  bars.forEach((b, i) => {
    b.visible = ear; if (!ear) return; const at = now + (i - 42) / 30, v = talkData.wave[Math.max(0, Math.round(at * 30))] || 0, up = back(ramp(bar, 10 + Math.abs(i - 42) * 0.006, 10.35 + Math.abs(i - 42) * 0.006)), leave = io(ramp(bar, 12, 12.5));
    b.position.set((i - 41.5) * 0.05, 1.86 - leave * 2, 4.7); b.scale.set(0.7, (0.04 + v * 0.62) * up, 0.7); const said = i <= 42; b.material.emissiveIntensity = said ? 1.3 : 0.12; b.material.emissive.set(said ? '#ffc400' : '#ffffff'); b.material.color.set(said ? '#ffd60a' : '#8a8a96');
  });

  shoot(scene, camera, t);
  if (bar < 11.8) shade(0.9, 0.7);
  // ---- what is said
  const B = b => b * BAR;
  say('41 tools.', {t, at: B(0.22), till: B(2.4), y: 0.86, size: 82, lit: [0]});
  say('Your agent tried them one by one.', {t, at: B(2.5), till: B(5), y: 0.88, size: 54, step: BEAT / 2, lit: [4, 5, 6]});
  if (going || t >= start && bar < 5) say(`call ${clamp(k + 1, 1, HOPS.length)}`, {t: 9, at: 0, y: 0.95, size: 34, font: 'Mono X', weight: 700, color: SOFT});
  say('None of them had eyes.', {t, at: B(5.1), till: B(6.5), y: 0.86, size: 66, lit: [4]});
  say('None of them had ears.', {t, at: B(6.6), till: B(7.75), y: 0.86, size: 66, lit: [4]});
  say('What if it could watch?', {t, at: B(8.1), till: B(9.9), y: 0.9, size: 66, lit: [4]});
  say('What if it could listen?', {t, at: B(10.05), till: B(11.9), y: 0.9, size: 66, lit: [4]});
  say('And what if it was one?', {t, at: B(12.05), till: B(14.1), y: 0.9, size: 66, lit: [5]});
  look.dark = 0;
}
