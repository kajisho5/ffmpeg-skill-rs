// The stage: one renderer, the light, the letters, the clock of the music, and the last look.
import * as T from 'three';
import { EffectComposer } from 'three/addons/postprocessing/EffectComposer.js';
import { RenderPass } from 'three/addons/postprocessing/RenderPass.js';
import { UnrealBloomPass } from 'three/addons/postprocessing/UnrealBloomPass.js';
import { ShaderPass } from 'three/addons/postprocessing/ShaderPass.js';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
export { T, RoundedBoxGeometry };

export const W = 1080, BEAT = 60 / 140, BAR = 4 * BEAT;
export const INK = '#101013', LIT = '#ffd60a', TEXT = '#f4f4f5', SOFT = '#a8a8b3', PASS = '#3ecf8e';
export const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
export const mix = (a, b, t) => a + (b - a) * t;
export const ramp = (t, a, b) => clamp((t - a) / (b - a));
export const out = t => 1 - Math.pow(1 - clamp(t), 3);
export const inn = t => Math.pow(clamp(t), 3);
export const io = t => (t = clamp(t)) < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
export const expo = t => t >= 1 ? 1 : t <= 0 ? 0 : 1 - Math.pow(2, -10 * t);
export const back = t => { t = clamp(t); const c = 1.9; return 1 + (c + 1) * Math.pow(t - 1, 3) + c * Math.pow(t - 1, 2); };
export const spring = (t, f = 3.2, d = 5) => t <= 0 ? 0 : 1 - Math.exp(-d * t) * Math.cos(f * 2 * Math.PI * t);
// 1 on a hit, dying away
export const hit = (t, at, len = 0.35) => t < at ? 0 : Math.exp(-(t - at) / len * 2.6);
export const pulse = (t, every = BEAT, len = 0.3) => Math.exp(-(((t % every) + every) % every) / len * 2.6);
export function random(seed) { let a = seed >>> 0; return () => { a = a + 0x6d2b79f5 | 0; let t = Math.imul(a ^ a >>> 15, 1 | a); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; }; }
export const noise = (t, s = 0) => Math.sin(t * 1.7 + s * 12.9) * 0.5 + Math.sin(t * 3.1 + s * 78.2) * 0.3 + Math.sin(t * 5.3 + s * 37.7) * 0.2;

export const canvas = document.getElementById('out'), pen = canvas.getContext('2d');
export const gl = new T.WebGLRenderer({antialias: false, powerPreference: 'high-performance'});
gl.setSize(W, W, false); gl.setPixelRatio(1);
gl.toneMapping = T.NoToneMapping; gl.shadowMap.enabled = true; gl.shadowMap.type = T.PCFShadowMap;

/* ---------- a dark studio: strips of light that metal can mirror ---------- */
function studio(warm) {
  const s = new T.Scene(), box = new T.BoxGeometry(1, 1, 1);
  const strip = (x, y, z, w, h, d, c, k) => { const m = new T.Mesh(box, new T.MeshBasicMaterial({color: new T.Color(c).multiplyScalar(k)})); m.position.set(x, y, z); m.scale.set(w, h, d); s.add(m); };
  const room = new T.Mesh(box, new T.MeshBasicMaterial({color: '#0b0b0e', side: T.BackSide})); room.scale.setScalar(20); s.add(room);
  strip(0, 9.5, 0, 9, 0.1, 3, '#ffffff', 9); strip(-9.5, 2, 2, 0.1, 9, 2.2, '#cfd6ff', 5); strip(9.5, 1, -3, 0.1, 7, 1.4, warm ? '#ffd60a' : '#ffffff', 7);
  strip(0, 3, 9.5, 8, 0.8, 0.1, '#ffffff', 3); strip(4, -2, -9.5, 3, 5, 0.1, '#8890a8', 2);
  const t = new T.PMREMGenerator(gl).fromScene(s, 0.02).texture; return t;
}
export const env = studio(false), envWarm = studio(true);

/* ---------- materials ---------- */
export const steel = (o = {}) => new T.MeshStandardMaterial({color: '#34343e', metalness: 0.92, roughness: 0.34, envMap: env, envMapIntensity: 1, ...o});
export const paper = (o = {}) => new T.MeshStandardMaterial({color: '#fafafa', metalness: 0.0, roughness: 0.42, envMap: env, envMapIntensity: 0.6, ...o});
export const lit = (k = 1.6, o = {}) => new T.MeshStandardMaterial({color: '#ffd60a', emissive: '#ffc400', emissiveIntensity: k, metalness: 0.1, roughness: 0.4, envMap: env, envMapIntensity: 0.3, ...o});
export const screen = (map, k = 1) => new T.MeshBasicMaterial({map, color: new T.Color(k, k, k), toneMapped: false});

/* ---------- letters ---------- */
const faces = {};
export async function letters() {
  for (const [n, f] of [['bold', 'Inter-ExtraBold.otf'], ['mono', 'JetBrainsMono-Bold.ttf']]) faces[n] = opentype.parse(await (await fetch('tex/' + f)).arrayBuffer());
  const add = async (n, f, w) => document.fonts.add(await new FontFace(n, `url(tex/${f})`, {weight: w}).load());
  await add('Inter X', 'Inter-ExtraBold.otf', '800'); await add('Inter X', 'Inter-SemiBold.otf', '600'); await add('Mono X', 'JetBrainsMono-Bold.ttf', '700');
}
const cut = new Map();
function glyph(face, ch, depth, bevel) {
  const key = face + ch + depth + bevel; if (cut.has(key)) return cut.get(key);
  const f = faces[face], g = f.charToGlyph(ch), p = new T.ShapePath();
  for (const c of g.getPath(0, 0, 1).commands) {
    if (c.type === 'M') p.moveTo(c.x, -c.y); else if (c.type === 'L') p.lineTo(c.x, -c.y);
    else if (c.type === 'C') p.bezierCurveTo(c.x1, -c.y1, c.x2, -c.y2, c.x, -c.y); else if (c.type === 'Q') p.quadraticCurveTo(c.x1, -c.y1, c.x, -c.y);
  }
  // in this font an outside runs one way and a hole the other; the bigger area is the outside
  const area = p.subPaths.map(s => T.ShapeUtils.area(s.getPoints(4))), big = area.reduce((a, b) => Math.abs(b) > Math.abs(a) ? b : a, 0);
  const shapes = p.toShapes(big > 0 ? true : false);
  const geo = shapes.length ? new T.ExtrudeGeometry(shapes, {depth, bevelEnabled: bevel > 0, bevelThickness: bevel, bevelSize: bevel * 0.6, bevelOffset: -bevel * 0.3, bevelSegments: 2, curveSegments: 7}) : null;
  const r = {geo, w: g.advanceWidth / f.unitsPerEm}; cut.set(key, r); return r;
}
/** Solid letters, one mesh each, in a group whose middle is at 0. userData.w: its width. */
export function solid(text, {size = 1, depth = 0.22, bevel = 0.018, mat, face = 'bold', track = -0.035, align = 0.5, colors} = {}) {
  const g = new T.Group(), f = faces[face]; let x = 0, prev = null; g.userData.letters = [];
  [...text].forEach((ch, i) => {
    const q = glyph(face, ch, depth, bevel), here = f.charToGlyph(ch);
    if (prev) x += f.getKerningValue(prev, here) / f.unitsPerEm + track;
    if (q.geo) { const m = new T.Mesh(q.geo, colors && colors[i] || mat); m.position.x = x; m.castShadow = true; m.receiveShadow = true; m.userData.x = x; m.userData.w = q.w; g.add(m); g.userData.letters.push(m); }
    x += q.w; prev = here;
  });
  const inner = new T.Group(); inner.add(...g.children); inner.position.set(-x * align, -0.36, -depth / 2); g.add(inner); g.scale.setScalar(size); g.userData.w = x * size; return g;
}
/** Make a group of letters this wide, whatever they say; `most`: but never taller than this size. */
export function wide(g, w, most = 9) { const k = g.scale.x, one = g.userData.w / k, s = Math.min(w / one, most); g.scale.setScalar(s); g.userData.w = one * s; g.userData.size = s; return g; }
/** The mark of a check that passed. */
export function tick(size = 1, depth = 0.22, mat) { const s = new T.Shape(); [[-0.5, 0.02], [-0.36, 0.16], [-0.14, -0.06], [0.38, 0.46], [0.52, 0.32], [-0.14, -0.34]].forEach(([x, y], i) => i ? s.lineTo(x, y) : s.moveTo(x, y)); s.closePath(); const m = new T.Mesh(new T.ExtrudeGeometry(s, {depth, bevelEnabled: true, bevelThickness: 0.02, bevelSize: 0.015, bevelSegments: 2}), mat || new T.MeshStandardMaterial({color: '#3ecf8e', emissive: '#1fae6d', emissiveIntensity: 0.9, roughness: 0.4, envMap: env, envMapIntensity: 0.4})); m.position.z = -depth / 2; const g = new T.Group(); g.add(m); g.scale.setScalar(size); g.userData.mesh = m; return g; }
/** A picture of a line of text, for a face of a block. */
export function label(text, {px = 64, color = TEXT, font = 'Mono X', weight = 700, pad = 0, w, h, bg, align = 'center'} = {}) {
  const c = document.createElement('canvas'), p = c.getContext('2d'); p.font = `${weight} ${px}px "${font}"`;
  c.width = w || Math.ceil(p.measureText(text).width + pad * 2 + 4); c.height = h || Math.ceil(px * 1.3 + pad * 2);
  if (bg) { p.fillStyle = bg; p.fillRect(0, 0, c.width, c.height); }
  p.font = `${weight} ${px}px "${font}"`; p.textBaseline = 'middle'; p.textAlign = align; p.fillStyle = color; p.fillText(text, align === 'center' ? c.width / 2 : pad, c.height / 2 + px * 0.04);
  const t = new T.CanvasTexture(c); t.colorSpace = T.SRGBColorSpace; t.anisotropy = 4; t.userData = {w: c.width, h: c.height}; return t;
}
/** The brand's yellow frame as a solid. */
export function frame(w, h, line = 0.06, depth = 0.1, r = 0.16, mat = lit(2)) {
  const round = (s, w, h, r) => { const x = -w / 2, y = -h / 2; s.moveTo(x + r, y); s.lineTo(x + w - r, y); s.quadraticCurveTo(x + w, y, x + w, y + r); s.lineTo(x + w, y + h - r); s.quadraticCurveTo(x + w, y + h, x + w - r, y + h); s.lineTo(x + r, y + h); s.quadraticCurveTo(x, y + h, x, y + h - r); s.lineTo(x, y + r); s.quadraticCurveTo(x, y, x + r, y); return s; };
  const s = round(new T.Shape(), w + line * 2, h + line * 2, r + line); s.holes.push(round(new T.Path(), w, h, r));
  const m = new T.Mesh(new T.ExtrudeGeometry(s, {depth, bevelEnabled: false, curveSegments: 10}), mat); m.position.z = -depth / 2; const g = new T.Group(); g.add(m); g.userData.mesh = m; return g;
}
/** A flat picture with round corners. */
export function card(w, h, r, map, k = 1) {
  const s = new T.Shape(), x = -w / 2, y = -h / 2; s.moveTo(x + r, y); s.lineTo(x + w - r, y); s.quadraticCurveTo(x + w, y, x + w, y + r); s.lineTo(x + w, y + h - r); s.quadraticCurveTo(x + w, y + h, x + w - r, y + h); s.lineTo(x + r, y + h); s.quadraticCurveTo(x, y + h, x, y + h - r); s.lineTo(x, y + r); s.quadraticCurveTo(x, y, x + r, y);
  const g = new T.ShapeGeometry(s, 8), p = g.attributes.position, uv = g.attributes.uv; for (let i = 0; i < p.count; i++) uv.setXY(i, (p.getX(i) - x) / w, (p.getY(i) - y) / h);
  return new T.Mesh(g, screen(map, k));
}

/** The point of the world that is seen at these pixels, on the plane z. */
export function seenAt(camera, x, y, z) { camera.updateMatrixWorld(); const v = new T.Vector3(x / W * 2 - 1, 1 - y / W * 2, 0.5).unproject(camera).sub(camera.position); return camera.position.clone().addScaledVector(v, (z - camera.position.z) / v.z); }

/* ---------- footage: numbered pictures, the one for a moment put on a texture ---------- */
const pictures = new Map();
export class Reel {
  constructor(folder, count, fps = 30) { this.folder = folder; this.count = count; this.fps = fps; this.at = -1; this.texture = new T.Texture(); this.texture.colorSpace = T.SRGBColorSpace; this.texture.minFilter = T.LinearFilter; this.texture.generateMipmaps = false; this.texture.flipY = false; this.texture.matrixAutoUpdate = true; }
  async load(i) { const n = `${this.folder}/${String(i).padStart(4, '0')}.jpg`; if (!pictures.has(n)) { const b = await (await fetch('tex/' + n)).blob(); pictures.set(n, await createImageBitmap(b, {imageOrientation: 'flipY'})); if (pictures.size > 90) { const k = pictures.keys().next().value; pictures.get(k).close(); pictures.delete(k); } } return pictures.get(n); }
  async show(seconds) { const i = Math.floor(clamp(seconds * this.fps, 0, this.count - 1)) + 1; if (i === this.at) return; this.at = i; const b = await this.load(i); if (this.texture.image !== b) { if (this.texture.image && (this.texture.image.width !== b.width)) this.texture.dispose(); this.texture.image = b; this.texture.needsUpdate = true; } }
}
/** A picture drawn for the moment: like a Reel, but by `draw(pen, seconds, w, h)`. */
export class Drawn {
  constructor(w, h, draw) { this.c = document.createElement('canvas'); this.c.width = w; this.c.height = h; this.p = this.c.getContext('2d'); this.draw = draw; this.texture = new T.CanvasTexture(this.c); this.texture.colorSpace = T.SRGBColorSpace; }
  async show(t) { this.p.save(); this.draw(this.p, t, this.c.width, this.c.height); this.p.restore(); this.texture.needsUpdate = true; }
}
export async function still(name) { const b = await createImageBitmap(await (await fetch('tex/' + name)).blob(), {imageOrientation: 'flipY'}); const t = new T.Texture(b); t.colorSpace = T.SRGBColorSpace; t.flipY = false; t.anisotropy = 8; t.needsUpdate = true; return t; }

/* ---------- the last look: bloom, a lens that errs a little on a hit, grain, and the light going up or down ---------- */
const target = new T.WebGLRenderTarget(W, W, {type: T.HalfFloatType, samples: 4});
const composer = new EffectComposer(gl, target), pass = new RenderPass(new T.Scene(), new T.PerspectiveCamera());
const bloom = new UnrealBloomPass(new T.Vector2(W / 2, W / 2), 0.5, 0.5, 0.9);
// a thing begins to glow little by little, or it flickers whenever it is about as bright as the edge
bloom.highPassUniforms.smoothWidth.value = 0.6;
// and a face that mirrors a lamp for one frame does not light the whole picture for that frame
{ const m = bloom.materialHighPassFilter, was = 'float v = luminance( texel.xyz );'; if (!m.fragmentShader.includes(was)) throw new Error('the bloom is another one');
  m.fragmentShader = m.fragmentShader.replace(was, 'float v = luminance( texel.xyz ); texel.xyz *= min( 1.0, 2.2 / max( v, 0.0001 ) ); v = min( v, 2.2 );'); m.needsUpdate = true; }
export const look = {bloom: 0.45, edge: 0.85, split: 0, flash: 0, dark: 0, twist: 0, zoom: 0, tint: 0, vignette: 0.9};
const last = new ShaderPass({
  uniforms: {tDiffuse: {value: null}, split: {value: 0}, flash: {value: 0}, dark: {value: 0}, seed: {value: 0}, twist: {value: 0}, zoom: {value: 0}, vig: {value: 1}},
  vertexShader: 'varying vec2 v; void main(){ v = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
  fragmentShader: `varying vec2 v; uniform sampler2D tDiffuse; uniform float split, flash, dark, seed, twist, zoom, vig;
    float h(vec2 p){ p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
    vec3 film(vec3 x){ x *= 0.92; return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0); }
    void main(){ vec2 c = v - 0.5; float r = dot(c, c); float a = twist * r; c = mat2(cos(a), -sin(a), sin(a), cos(a)) * c; c *= 1.0 - zoom * (0.5 - r);
      vec2 d = c * (split * (0.4 + r * 2.0)); vec3 o;
      o.r = texture2D(tDiffuse, c + 0.5 + d).r; o.g = texture2D(tDiffuse, c + 0.5).g; o.b = texture2D(tDiffuse, c + 0.5 - d).b;
      o *= 1.0 - vig * smoothstep(0.12, 0.62, r); o *= 1.0 + flash * 2.5; o = film(o); o = mix(o, vec3(1.0, 0.98, 0.9), flash * flash); o *= 1.0 - dark;
      o = pow(o, vec3(1.0 / 2.2)); o += (h(v * 971.0 + seed) - 0.5) * 0.022; gl_FragColor = vec4(o, 1.0); }`,
});
composer.addPass(pass); composer.addPass(bloom); composer.addPass(last);
export function shoot(scene, camera, t) {
  pass.scene = scene; pass.camera = camera; bloom.strength = look.bloom; bloom.radius = 0.5; bloom.threshold = look.edge - 0.05;
  const u = last.uniforms; u.split.value = look.split; u.flash.value = clamp(look.flash); u.dark.value = clamp(look.dark); u.seed.value = (t * 60 % 97) / 97; u.twist.value = look.twist; u.zoom.value = look.zoom; u.vig.value = look.vignette;
  composer.render(); pen.globalAlpha = 1; pen.globalCompositeOperation = 'source-over'; pen.drawImage(gl.domElement, 0, 0);
}

/* ---------- words over the picture, lit as they are said ---------- */
/** The picture goes darker towards an edge, so words can be read on it. */
export function shade(k = 0.8, from = 0.7, to = 1) { const g = pen.createLinearGradient(0, from * W, 0, to * W); g.addColorStop(0, 'rgba(5,5,7,0)'); g.addColorStop(0.5, `rgba(5,5,7,${k * 0.75})`); g.addColorStop(1, `rgba(5,5,7,${k})`); pen.fillStyle = g; pen.fillRect(0, Math.min(from, to) * W, W, Math.abs(to - from) * W); }
export function say(text, {t, at, till = 1e9, y = 0.86, size = 58, lit: which = [], step = BEAT / 2, color = TEXT, font = 'Inter X', weight = 800, glow = 1} = {}) {
  if (t < at || t > till) return;
  const a = out((t - at) / 0.22) * (1 - inn((t - (till - 0.18)) / 0.18)); if (a <= 0) return;
  const ws = text.split(' '); pen.save(); pen.font = `${weight} ${size}px "${font}"`; pen.textBaseline = 'middle'; pen.textAlign = 'left';
  const gap = pen.measureText(' ').width, w = ws.map(x => pen.measureText(x).width), all = w.reduce((p, q) => p + q, 0) + gap * (ws.length - 1); let x = (W - all) / 2;
  ws.forEach((s, i) => {
    const q = out((t - at - i * step) / 0.2); if (q > 0) {
      const on = which.includes(i); pen.globalAlpha = a * q; pen.fillStyle = on ? LIT : color; pen.shadowColor = on && glow ? 'rgba(255,200,0,.55)' : 'rgba(0,0,0,.6)'; pen.shadowBlur = on ? 34 : 22;
      pen.fillText(s, x, y * W + (1 - q) * size * 0.35);
    } x += w[i] + gap;
  }); pen.restore();
}

/* ---------- the music: its measured strength when it is there, else what the grid says ---------- */
export const music = {data: null};
export function level(t) {
  const d = music.data; if (d) { const i = t * d.fps, k = Math.floor(i), f = i - k, g = a => mix(a[clamp(k, 0, a.length - 1)], a[clamp(k + 1, 0, a.length - 1)], f); return {low: g(d.low), mid: g(d.mid), high: g(d.high), all: g(d.all)}; }
  const bar = t / BAR, drop = bar >= 16 && bar < 24 || bar >= 40 && bar < 48, build = bar >= 8 && bar < 16 || bar >= 32 && bar < 40, k = drop ? 1 : build ? 0.45 : 0.25;
  const wob = 0.5 + 0.5 * Math.sin(t / BEAT * Math.PI * (Math.floor(bar) % 2 ? 4 : 3));
  return {low: k * Math.max(pulse(t, BAR, 0.5), pulse(t - 2 * BEAT, BAR, 0.4) * 0.8), mid: k * wob, high: k * pulse(t, BEAT / 2, 0.12), all: k * (0.5 + 0.5 * pulse(t, BEAT))};
}
