const D = JSON.parse(document.getElementById('data').textContent), say = D.say, $ = id => document.getElementById(id);
const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
const seen = (el, then, share = 0.3) => new IntersectionObserver((all, me) => all.forEach(e => then(e.isIntersecting, me)), {threshold: share}).observe(el);

/* the page has a playhead too */
const head = () => $('head').style.setProperty('--at', scrollY / Math.max(1, document.documentElement.scrollHeight - innerHeight));
addEventListener('scroll', head, {passive: true}); addEventListener('resize', head); head();

document.querySelectorAll('[data-copy]').forEach(b => {
  const was = b.textContent;
  b.onclick = async () => {
    const from = $(b.dataset.copy);
    try { await navigator.clipboard.writeText(from.textContent.trim()); b.textContent = say.copied; } catch { getSelection().selectAllChildren(from); b.textContent = say.select; }
    setTimeout(() => b.textContent = was, 1600);
  };
});

/* ---------- the stage ----------
   One clip and what the program found in it: `kept` are the stretches it keeps, `frames` where its window
   stands, `words` what is said. A word that is struck takes its stretch with it. Two players take turns, so
   the next stretch is ready when the one before it ends. */
const V = [$('v0'), $('v1')], screen = $('screen'), struck = new Set();
let after = false, hears = false, turn = 0, piece = 0, playing = false, wanted = false, story = [];
const whole = [[0, D.seconds]];
let cut = [];   // what is played when it is cut
function recut() {
  let all = D.kept.map(p => [...p]);
  for (const i of struck) {
    const a = D.words[i][1] - 0.04, b = D.words[i][2] + 0.04;
    all = all.flatMap(([x, y]) => b <= x || a >= y ? [[x, y]] : [[x, a], [b, y]]).filter(([x, y]) => y - x > 0.12);
  }
  cut = all;
}
recut();
const pieces = () => after ? cut : whole, long = all => all.reduce((n, [a, b]) => n + b - a, 0);
const clock = s => `${Math.floor(s / 60)}:${(s % 60).toFixed(1).padStart(4, '0')}`;
const inClip = t => { let n = 0; for (const [a, b] of cut) { if (t < b) return n + Math.max(0, t - a); n += b - a; } return n; };
const cur = () => V[turn], other = () => V[1 - turn];

function go(t) {
  const p = pieces(); piece = p.findIndex(([, b]) => t < b - 0.03); if (piece < 0) piece = 0, t = p[0][0];
  cur().currentTime = Math.max(t, p[piece][0]); ready(); draw();
}
function ready() { const p = pieces(), n = p[(piece + 1) % p.length]; if (p.length > 1 && Math.abs(other().currentTime - n[0]) > 0.02) other().currentTime = n[0]; }
function onward() {
  const p = pieces(), n = (piece + 1) % p.length;
  if (p.length > 1 && other().readyState > 1 && !other().seeking) {
    turn = 1 - turn; cur().classList.remove('off'); other().classList.add('off'); other().pause(); cur().play().catch(() => {});
  } else cur().currentTime = p[n][0];
  piece = n; ready();
}
function tick() {
  if (!playing) return;
  if (cur().currentTime >= pieces()[piece][1] - 0.02 && !cur().seeking) onward();
  draw(); requestAnimationFrame(tick);
}
async function play(on) {
  if (on) try { await cur().play(); $('big').hidden = true; } catch { on = false; $('big').hidden = false; }
  else V.forEach(v => v.pause());
  if (on && !playing) { playing = true; requestAnimationFrame(tick); }
  playing = on; $('play').textContent = on ? say.pause : say.play;
}

/* what is seen now */
const wordAt = t => { let n = -1; D.words.forEach((w, i) => { if (w[1] - 0.03 <= t) n = i; }); return n >= 0 && t < D.words[n][2] + 0.45 ? n : -1; };
let shown = -2;
function draw() {
  const t = cur().currentTime, now = hears ? wordAt(t) : -1;
  let left = D.frames[0][1]; for (const [from, x] of D.frames) if (from <= t + 0.04) left = x;
  $('win').style.setProperty('--x', `${left * 100}%`);
  const all = after ? long(cut) : D.seconds, at = after ? inClip(t) : t;
  $('line').style.setProperty('--p', `${at / all * 100}%`);
  $('clock').innerHTML = `<b>${clock(at)}</b> / ${clock(all)}` + (after ? ` · ${say.out.replace('N', (D.seconds - all).toFixed(1))}` : '');
  if (now === shown) return;
  shown = now; buttons.forEach((b, i) => b.classList.toggle('on', i === now));
  const page = now < 0 ? null : D.pages.find(l => l.flat().includes(now));
  $('cap').replaceChildren(...(page || []).map(line => {
    const row = document.createElement('div');
    line.filter(i => !struck.has(i)).forEach(i => { const w = document.createElement(i === now ? 'b' : 'span'); w.textContent = D.words[i][0].replace(/[.,]$/, ''); row.append(w, ' '); });
    return row;
  }));
}

/* the line: every stretch, those that are taken out close up */
const wave = (a, b) => { const r = D.per, n = Math.max(1, Math.round((b - a) * r / 2)); let d = ''; for (let i = 0; i < n; i++) { const h = Math.max(1.4, D.wave[Math.min(D.wave.length - 1, Math.round((a + (i + 0.5) / n * (b - a)) * r))] / 100 * 50); d += `M${i * 4 + 1} ${32 - h / 2}h2v${h.toFixed(1)}h-2z`; } return `<svg viewBox="0 0 ${n * 4} 64" preserveAspectRatio="none"><path d="${d}"/></svg>`; };
let gaps = '';
function rule() {
  const all = []; let last = 0;
  for (const [a, b] of cut) { if (a > last) all.push([last, a, 0]); all.push([a, b, 1]); last = b; }
  if (last < D.seconds) all.push([last, D.seconds, 0]);
  const known = gaps; gaps = all.filter(p => !p[2]).map(p => p[0] + '-' + p[1]).join(' ');
  $('line').innerHTML = all.map(([a, b, k]) => `<i class="${k ? 'kept' : `gap${after && known.split(' ').includes(a + '-' + b) ? ' gone' : ''}`}" style="--n:${(b - a).toFixed(3)}" data-a="${a}" data-b="${b}">${wave(a, b)}</i>`).join('') + '<span class="now"></span>';
  requestAnimationFrame(() => requestAnimationFrame(close));
}
const close = () => $('line').querySelectorAll('.gap').forEach(g => g.classList.toggle('gone', after));
function drag(e) {
  if (e.type === 'pointerdown') $('line').setPointerCapture(e.pointerId); else if (!e.buttons) return;
  finish();
  for (const s of $('line').children) { const r = s.getBoundingClientRect(); if (e.clientX >= r.left && e.clientX <= r.right && s.dataset.a) return go(+s.dataset.a + (e.clientX - r.left) / r.width * (s.dataset.b - s.dataset.a)); }
}
$('line').onpointerdown = $('line').onpointermove = drag;

/* the words */
const buttons = [];
D.sentences.forEach(([a, b]) => {
  const p = document.createElement('p'), time = document.createElement('time'), line = document.createElement('span'); time.textContent = clock(D.words[a][1]).slice(0, -2);
  for (let i = a; i < b; i++) {
    const quiet = i ? D.words[i][1] - D.words[i - 1][2] : D.words[i][1];
    if (quiet > 1) { const s = document.createElement('small'); s.textContent = `${quiet.toFixed(1)} s`; s.title = say.quiet; line.append(s); }
    const w = document.createElement('button'); w.type = 'button'; w.textContent = D.words[i][0]; w.tabIndex = i ? -1 : 0; w.setAttribute('aria-pressed', 'false');
    w.onclick = () => strike(i); w.onkeydown = e => { const to = {ArrowRight: i + 1, ArrowDown: i + 1, ArrowLeft: i - 1, ArrowUp: i - 1, Home: 0, End: buttons.length - 1}[e.key]; if (to === undefined || !buttons[to]) return; e.preventDefault(); w.tabIndex = -1; buttons[to].tabIndex = 0; buttons[to].focus(); };
    line.append(w); buttons.push(w);
  }
  p.append(time, line); $('said').append(p);
});
function strike(i) {
  finish(); struck.has(i) ? struck.delete(i) : struck.add(i);
  if (struck.size === D.words.length) struck.delete(i);
  buttons[i].setAttribute('aria-pressed', struck.has(i)); choose(true);
  recut(); rule(); shown = -2;
  // from a little before it, so that what is missing can be heard
  go(Math.max(0, D.words[i][1] - 0.9)); play(true);
}
function choose(on) { after = on; $('after').setAttribute('aria-checked', on); $('before').setAttribute('aria-checked', !on); screen.classList.toggle('raw', !on); hears = on; close(); }
$('before').onclick = () => { const t = cur().currentTime; finish(); choose(false); go(t); };
$('after').onclick = () => { const t = cur().currentTime; finish(); choose(true); go(t); };
$('play').onclick = () => { finish(); wanted = !playing; play(!playing); };
$('big').onclick = () => { wanted = true; play(true); };
$('sound').onclick = () => { finish(); const loud = V[0].muted; V.forEach(v => v.muted = !loud); $('sound').textContent = loud ? say.mute : say.loud; if (loud && !playing) { wanted = true; play(true); } };

/* It watches. It listens. It cuts. The headline says it as it happens. */
const lines = [...$('h1').children];
function finish() { if (!story) return; story.forEach(clearTimeout); story = null; lines.forEach(l => l.classList.remove('on')); $('cut').classList.add('done'); choose(true); }
function tell() {
  const at = (ms, then) => story.push(setTimeout(then, ms)), light = n => lines.forEach((l, i) => l.classList.toggle('on', i === n));
  at(900, () => { light(0); screen.classList.remove('raw'); });
  at(2100, () => { light(1); hears = true; shown = -2; });
  at(3500, () => { light(-1); $('cut').classList.add('done'); choose(true); go(cur().currentTime); });
  at(3600, () => { story = null; });
}
rule();
if (still || navigator.connection && navigator.connection.saveData) { finish(); go(7.9); $('big').hidden = false; $('play').textContent = say.play; }
else {
  let told = false;
  V[0].addEventListener('loadedmetadata', () => { if (!told) go(3.95); }, {once: true}); if (V[0].readyState) go(3.95);
  seen(screen, async on => {
    if (on && !told) { told = wanted = true; await play(true); if (playing) tell(); else finish(); } else if (on ? wanted && !playing : playing) play(on);
  }, 0.35);
}

/* ---------- wishes ---------- */
const tiles = [...document.querySelectorAll('.tile')];
function wish() {
  const on = tiles.filter(t => t.getAttribute('aria-pressed') === 'true'), parts = on.map(t => t.dataset.say), last = parts.length - 1;
  $('wish').textContent = !parts.length ? say.nothing : say.ask.replace('N', parts.reduce((all, p, i) => all + (i ? i === last ? say.and : say.comma : '') + p, ''));
  const call = $('call'); call.replaceChildren(`ffmpeg-skill edit talk.mp4${on.map(t => t.dataset.in || '').join('')} -o out.mp4`);
  on.filter(t => t.dataset.add).forEach(t => { const b = document.createElement('b'); b.textContent = t.dataset.add; call.append(' ', b); });
}
tiles.forEach(t => {
  t.onclick = () => {
    const on = t.getAttribute('aria-pressed') !== 'true'; t.setAttribute('aria-pressed', on);
    // a blurred ground needs a frame that is not filled
    if (on && t.dataset.needs) tiles.find(x => x.dataset.is === t.dataset.needs).setAttribute('aria-pressed', 'true');
    if (!on) tiles.filter(x => x.dataset.needs === t.dataset.is).forEach(x => x.setAttribute('aria-pressed', 'false'));
    // a stretch is said of one clip, so not of two that are joined
    if (on) tiles.filter(x => x.dataset.not === t.dataset.is || x.dataset.is === t.dataset.not).forEach(x => x.setAttribute('aria-pressed', 'false'));
    wish();
  };
  const v = t.querySelector('video'); if (v && !still) seen(v, on => on ? v.play().catch(() => {}) : v.pause(), 0.4);
});
wish();

$('open').onclick = () => { const f = document.createElement('iframe'); f.src = D.editor; f.title = say.editor; f.allow = 'clipboard-write'; $('desk').replaceChildren(f); f.focus(); };

$('piles').classList.add('wait'); seen($('piles'), (on, me) => { if (on) { $('piles').classList.remove('wait'); me.disconnect(); } }, 0.25);
if (new URLSearchParams(location.search).get('lang') === 'ja' && D.ja) location.replace(D.ja);
