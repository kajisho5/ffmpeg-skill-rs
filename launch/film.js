// film.js stills OUTDIR t t t ...      or      film.js frames OUTDIR FROM TO [every] : numbered pictures, 60 a second
const { chromium } = require('playwright'); const http = require('http'), fs = require('fs'), path = require('path');
const TYPES = {'.js': 'text/javascript', '.html': 'text/html', '.json': 'application/json', '.jpg': 'image/jpeg', '.png': 'image/png'};
(async () => {
  const [, , how, dir, ...rest] = process.argv; fs.mkdirSync(dir, {recursive: true});
  const srv = http.createServer((q, a) => { const f = path.join(__dirname, decodeURIComponent(q.url.split('?')[0])); if (!f.startsWith(__dirname) || !fs.existsSync(f)) { a.writeHead(404); return a.end(); } a.writeHead(200, {'content-type': TYPES[path.extname(f)] || 'application/octet-stream'}); fs.createReadStream(f).pipe(a); }).listen(0, '127.0.0.1');
  const b = await chromium.launch({args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist']}); const p = await b.newPage({viewport: {width: 1080, height: 1080}});
  p.on('console', m => { const t = m.text(); if (!/GPU stall|GL Driver/.test(t)) console.log(t.slice(0, 600)); }); p.on('pageerror', e => console.log(String(e).slice(0, 900)));
  await p.goto(`http://127.0.0.1:${srv.address().port}/film.html`); await p.waitForFunction(() => window.ready, null, {timeout: 90000});
  const save = async (t, name, q) => fs.writeFileSync(path.join(dir, name), Buffer.from(await p.evaluate(([t, q]) => shot(t, q), [t, q]), 'base64'));
  if (how === 'stills') for (const t of rest) { const a = Date.now(); await save(+t, `${(+t).toFixed(2).padStart(5, '0')}.jpg`, 0.92); console.log(t, Date.now() - a, 'ms'); }
  else { const [from, to, every = 1] = rest.map(Number), a = Date.now(); let n = 0; for (let i = Math.round(from * 60); i < Math.round(to * 60); i += every) { const name = `${String(i).padStart(5, '0')}.jpg`; if (fs.existsSync(path.join(dir, name))) continue; await save(i / 60, name + '.part', 0.96); fs.renameSync(path.join(dir, name + '.part'), path.join(dir, name)); if (++n % 60 === 0) console.log(i, ((Date.now() - a) / n).toFixed(0), 'ms a frame'); } console.log('done', n); }
  await b.close(); srv.close();
})().catch(e => { console.error(String(e).slice(0, 1500)); process.exit(1); });
