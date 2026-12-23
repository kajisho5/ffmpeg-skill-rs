// Bars 24 to 32, the breath: one call, what came of it; and the same by hand, in a browser, on a phone.
import { T, RoundedBoxGeometry, W, BEAT, BAR, clamp, mix, ramp, out, inn, io, expo, back, spring, hit, pulse, random, noise, steel, lit, label, frame, card, solid, Reel, look, say, shade, level, LIT, TEXT, SOFT, PASS, shoot, paper, env, screen, still, wide, tick, pen, seenAt } from './stage.js';

let scene, camera, data, wideP, phone, talk, short, floor, key, warm, ed = [], edG, cursor, ring, hand, ticks = [], sweep;
const EW = 6.4, EH = 4.0, px = (x, y) => new T.Vector3((x / 1200 - 0.5) * EW, (0.5 - y / 750) * EH, 0);

export async function make(d) {
  data = d; scene = new T.Scene(); scene.background = new T.Color('#0a0a0d'); scene.fog = new T.Fog('#0a0a0d', 11, 26); camera = new T.PerspectiveCamera(33, 1, 0.1, 60);
  key = new T.DirectionalLight('#fff6df', 1.6); key.position.set(-3, 6, 7); scene.add(key); warm = new T.PointLight('#ffd60a', 0, 14, 1.6); scene.add(warm);
  floor = new T.Mesh(new T.PlaneGeometry(80, 80), new T.MeshStandardMaterial({color: '#0d0d12', metalness: 0.7, roughness: 0.35, envMap: env, envMapIntensity: 0.3})); floor.rotation.x = -Math.PI / 2; floor.position.y = -2.35; scene.add(floor);
  talk = new Reel('talk', 921); wideP = new T.Group(); wideP.add(card(4.9, 2.756, 0.1, talk.texture, 1)); const b1 = new T.Mesh(new RoundedBoxGeometry(5.0, 2.86, 0.1, 3, 0.05), steel()); b1.position.z = -0.06; wideP.add(b1); scene.add(wideP);
  short = new Reel('short', 623); phone = new T.Group(); const w = 2.0, h = w * 16 / 9; const body = new T.Mesh(new RoundedBoxGeometry(w + 0.16, h + 0.16, 0.2, 5, 0.1), steel({color: '#1c1c22'})); body.position.z = -0.11; phone.add(body, card(w, h, 0.1, short.texture, 1)); phone.userData.rim = frame(w + 0.02, h + 0.02, 0.055, 0.12, 0.12, lit(1.2)); phone.add(phone.userData.rim); scene.add(phone);
  sweep = frame(2.756 * 9 / 16, 2.756, 0.05, 0.1, 0.1, lit(1.8)); wideP.add(sweep);
  for (let i = 0; i < 4; i++) { const k = tick(0.42, 0.2); scene.add(k); ticks.push(k); }
  // the editor, and a hand that strikes a word
  edG = new T.Group(); const back1 = new T.Mesh(new RoundedBoxGeometry(EW + 0.12, EH + 0.12, 0.14, 4, 0.06), steel({color: '#1c1c22'})); back1.position.z = -0.08; edG.add(back1); edG.userData.back = back1;
  for (const [i, n] of ['ed_a.jpg', 'ed_b.jpg', 'ed_c.jpg'].entries()) { const c = card(EW, EH, 0.08, await still(n), 1); c.position.z = i * 0.002; c.material.transparent = true; edG.add(c); ed.push(c); } scene.add(edG);
  const s = new T.Shape(); [[0, 0], [0, -1], [0.24, -0.78], [0.4, -1.14], [0.56, -1.07], [0.4, -0.72], [0.72, -0.72]].forEach(([x, y], i) => i ? s.lineTo(x, y) : s.moveTo(x, y)); cursor = new T.Group(); const cm = new T.Mesh(new T.ExtrudeGeometry(s, {depth: 0.12, bevelEnabled: true, bevelThickness: 0.03, bevelSize: 0.03, bevelSegments: 2}), [new T.MeshBasicMaterial({color: '#ffffff'}), new T.MeshBasicMaterial({color: '#101013'})]); cursor.add(cm); cursor.scale.setScalar(0.2); edG.add(cursor);
  ring = new T.Mesh(new T.RingGeometry(0.9, 1, 40), new T.MeshBasicMaterial({color: new T.Color('#ffd60a').multiplyScalar(2), transparent: true, depthWrite: false})); ring.renderOrder = 5; cursor.children[0].renderOrder = 6; for (const m of cursor.children[0].material) { m.transparent = true; } edG.add(ring);
  hand = new T.Group(); const pw = 1.92, ph = pw * 844 / 390, pb = new T.Mesh(new RoundedBoxGeometry(pw + 0.14, ph + 0.14, 0.22, 6, 0.11), steel({color: '#25252d'})); pb.position.z = -0.12; hand.add(pb, card(pw, ph, 0.14, await still('ed_phone.jpg'), 1)); hand.userData.rim = frame(pw + 0.02, ph + 0.02, 0.05, 0.12, 0.15, lit(1)); hand.add(hand.userData.rim); scene.add(hand);
}

const typed = (text, t, at, till, y) => { const n = Math.floor(ramp(t, at, till) * text.length + 0.001); if (t < at - 0.2) return; pen.save(); pen.font = '700 34px "Mono X"'; pen.textBaseline = 'middle'; const w = pen.measureText('$ ' + text).width, x = (W - w) / 2; pen.globalAlpha = out((t - at + 0.2) / 0.2); pen.fillStyle = 'rgba(28,28,36,.92)'; pen.beginPath(); pen.roundRect(x - 34, y * W - 40, w + 68, 80, 18); pen.fill(); pen.fillStyle = SOFT; pen.fillText('$', x, y * W + 2); pen.fillStyle = TEXT; const a = pen.measureText('$ ').width; pen.fillText(text.slice(0, n), x + a, y * W + 2); if (n < text.length || t % 0.86 < 0.43) { pen.fillStyle = LIT; pen.fillRect(x + a + pen.measureText(text.slice(0, n)).width + 3, y * W - 20, 16, 40); } pen.restore(); };
const fact = (text, t, at, x, y) => { const q = out((t - at) / 0.25); if (q <= 0) return; pen.save(); pen.globalAlpha = q; pen.font = '800 46px "Inter X"'; pen.textBaseline = 'middle'; pen.fillStyle = TEXT; pen.shadowColor = 'rgba(0,0,0,.7)'; pen.shadowBlur = 20; pen.fillText(text, x + (1 - q) * 30, y); pen.restore(); };

export async function draw(t) {
  const bar = t / BAR, L = level(t); look.bloom = 0.32; look.edge = 1.0; look.split = 0.0015; look.flash = 0; look.vignette = 0.9; look.zoom = 0; look.twist = 0; look.dark = 1 - out(ramp(bar, 24, 24.35));
  const first = bar < 28; wideP.visible = phone.visible = first; edG.visible = !first && bar < 31.2; hand.visible = bar >= 30; warm.intensity = 8 * L.low;
  if (first) {
    // the wide picture and the clip made of it are at the same moment, over the cut too
    const K = data.plan.kept, u = t - 24 * BAR, run = 5.3 + u, cut = run > K[2][1], src = cut ? K[3][0] + run - K[2][1] : run, before = K[0][1] - K[0][0] + K[1][1] - K[1][0], made = cut ? before + K[2][1] - K[2][0] + src - K[3][0] : before + Math.max(0, src - K[2][0]);
    const go = io(ramp(bar, 25.75, 26.5)); await talk.show(src); await short.show(made);
    const face = (data.plan.moves[cut ? 3 : 2][2] + 81 / 512 - 0.5) * 4.9;
    wideP.position.set(mix(0, -1.05, go), mix(0.35, 0.95, go), mix(0, -2.6, go)); wideP.rotation.set(0, mix(0, 0.42, go) + Math.sin(t * 0.7) * 0.02, 0); wideP.children[0].material.color.setScalar(mix(1, 0.6, go));
    sweep.visible = bar > 25.5; const sc = ramp(bar, 25.5, 25.78); sweep.position.set(mix(-1.7, face, back(sc)), 0, 0.07); sweep.userData.mesh.material.emissiveIntensity = 1.2 + hit(t, 25.78 * BAR, 0.3) * 3;
    const come = spring(t - 25.8 * BAR, 0.9, 4.4); phone.visible = bar > 25.8; phone.position.set(mix(face, 1.3, clamp(come, 0, 1.1)), mix(0.35, 0.28, clamp(come)), mix(0.2, 1.1, clamp(come, 0, 1.2))); phone.rotation.set(0, mix(0, -0.3, clamp(come, 0, 1.1)) + Math.sin(t * 0.8) * 0.05, 0); phone.scale.setScalar(mix(0.775, 0.96, clamp(come, 0, 1.1))); phone.userData.rim.userData.mesh.material.emissiveIntensity = 1.75 + hit(t, 25.8 * BAR, 0.5) * 2.2 + L.low * 0.6;
    camera.position.set(Math.sin(t * 0.35) * 0.35, 0.35, mix(9.6, 9.2, ramp(bar, 24, 28))); camera.lookAt(0, 0.05, 0);
    ticks.forEach((k, i) => { const at = (26.35 + i * 0.375) * BAR, e = spring(t - at, 2.2, 8); k.visible = t > at; k.scale.setScalar(0.3 * clamp(e, 0, 1.4)); k.position.copy(seenAt(camera, 158, 672 + i * 68, 1.2)); k.rotation.y = (1 - clamp(e)) * 3; });
    look.dark = Math.max(look.dark, inn(ramp(bar, 27.85, 28)));
  } else {
    // ---- by hand
    for (const k of ticks) k.visible = false;
    const inE = out(ramp(bar, 28, 28.5)), word = px(63.3, 127), button = px(60.6, 87), tl = px(330, 655);
    const to = io(ramp(bar, 28.35, 28.72)), click1 = 28.75 * BAR, up = io(ramp(bar, 28.95, 29.15)), click2 = 29.25 * BAR, off = io(ramp(bar, 29.45, 29.8));
    const p = px(420, 420).lerp(word, to).lerp(button, up).lerp(px(520, 470), off); cursor.position.set(p.x, p.y, 0.05); const press = Math.max(hit(t, click1, 0.16), hit(t, click2, 0.16)); cursor.scale.setScalar(0.2 * (1 - press * 0.22));
    const r1 = t > click2 ? click2 : click1, q = clamp((t - r1) / 0.4); ring.visible = t > click1 && q < 1; ring.position.set((r1 === click1 ? word : button).x, (r1 === click1 ? word : button).y, 0.03); ring.scale.setScalar(0.08 + expo(q) * 0.42); ring.material.opacity = 1 - q;
    ed[1].material.opacity = t >= click1 && t < click2 + 0.02 ? 1 : 0; ed[2].material.opacity = out(ramp(t, click2, click2 + 0.12)); ed[1].visible = ed[1].material.opacity > 0; ed[2].visible = ed[2].material.opacity > 0; look.flash = hit(t, click2, 0.14) * 0.14;
    const near = io(ramp(bar, 28.3, 28.75)) * (1 - io(ramp(bar, 29.35, 29.75))), low = io(ramp(bar, 29.35, 29.75)) * (1 - io(ramp(bar, 29.95, 30.2))), away = io(ramp(bar, 30, 30.7));
    const at = new T.Vector3(0, 0.1, 0).lerp(new T.Vector3(word.x + 1.25, word.y - 0.35, 0), near).lerp(new T.Vector3(tl.x, tl.y + 0.5, 0), low);
    edG.position.set(-away * 5.2, 0.12, -away * 3); edG.rotation.set(0, mix(-0.55, 0, inE) + away * 0.9 + Math.sin(t * 0.6) * 0.02, 0); edG.scale.setScalar(mix(0.86, 1, inE));
    camera.position.set(at.x + Math.sin(t * 0.4) * 0.25 + near * 0.15, at.y + 0.1, mix(mix(11.4, 5.4, near), 6.0, low)); camera.lookAt(at.x, at.y + 0.02, 0); if (away > 0) { camera.position.lerp(new T.Vector3(0, 0.25, 9.6), away); camera.lookAt(new T.Vector3(0, 0.05, 0)); }
    const come = spring(t - 30.15 * BAR, 0.8, 4); hand.position.set(mix(5.5, 0, clamp(come, 0, 1.15)), 0.32, 0.6); hand.rotation.set(0, mix(-2.4, 0.12, clamp(come, 0, 1.1)) + Math.sin(t * 0.9) * 0.08, 0.0); hand.userData.rim.userData.mesh.material.emissiveIntensity = 1.7 + L.low * 0.6 + hit(t, 31 * BAR, 0.5);
    look.dark = Math.max(1 - out(ramp(bar, 28, 28.25)), inn(ramp(bar, 31.75, 32)));
  }
  shoot(scene, camera, t); const B = b => b * BAR; shade(0.88, 0.76);
  if (first) {
    if (bar < 26.2) typed('ffmpeg-skill make short talk.mp4', t, B(24.35), B(25.35), 0.885);
    const X = 262, Y = i => 634 + i * 84;
    ['1080×1920', '30.7 s → 20.8 s', '−14.0 LUFS', '7 checks passed'].forEach((x, i) => fact(x, t, B(26.35 + i * 0.375), 205, 672 + i * 68));
    say('One call. Nothing else to do.', {t, at: B(26.3), till: B(27.9), y: 0.925, size: 50, lit: [0, 1]});
  } else {
    say('Or do it by hand.', {t, at: B(28.1), till: B(28.95), y: 0.91, size: 64});
    say('Strike a word. The picture is cut.', {t, at: B(29.0), till: B(30.1), y: 0.91, size: 54, step: BEAT / 3, lit: [0, 1, 2]});
    say('One HTML file. Even on a phone.', {t, at: B(30.3), till: B(31.85), y: 0.935, size: 54, step: BEAT / 2, lit: [0, 1, 2]});
  }
}
