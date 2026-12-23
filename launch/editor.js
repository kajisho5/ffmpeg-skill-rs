// the real editor, before, while and after a word is struck; and on a phone
const { chromium, devices } = require('playwright');
(async () => {
  const b = await chromium.launch({args: ['--autoplay-policy=no-user-gesture-required']});
  const open = async o => { const x = await b.newContext({locale: 'en-US', ...o}), p = await x.newPage(); await p.goto('file://' + process.argv[2]); await p.waitForFunction(() => plan && plan.of && cur().readyState >= 2 && thumbs.length > (innerWidth < 600 ? 1 : 9), null, {timeout: 40000}); await p.evaluate(() => { DATA.live = true; set({}); }); await p.waitForTimeout(900); return p; };
  const p = await open({viewport: {width: 1200, height: 750}, deviceScaleFactor: 1.6}), at = i => p.evaluate(i => { const r = spans[i].getBoundingClientRect(); return [(r.left + r.right) / 2, (r.top + r.bottom) / 2]; }, i);
  await p.evaluate(() => go(5.45)); await p.waitForTimeout(900); await p.screenshot({path: 'tex/ed_a.jpg', type: 'jpeg', quality: 92});
  await p.evaluate(() => { sel = [3, 3]; words(); popup(); }); await p.waitForTimeout(300); await p.screenshot({path: 'tex/ed_b.jpg', type: 'jpeg', quality: 92}); const w = await at(3), q = await p.evaluate(() => { const r = document.querySelector('#pop button').getBoundingClientRect(); return [(r.left + r.right) / 2, (r.top + r.bottom) / 2]; });
  await p.evaluate(() => { unselect(); set({cut: [[4.03, 4.25]]}); }); await p.waitForTimeout(1200); await p.evaluate(() => go(5.45)); await p.waitForTimeout(700); await p.screenshot({path: 'tex/ed_c.jpg', type: 'jpeg', quality: 92});
  console.log(JSON.stringify({word: w, button: q}));
  const m = await open({viewport: {width: 390, height: 844}, deviceScaleFactor: 2.2, isMobile: true, hasTouch: true}); await m.evaluate(() => go(16.75)); await m.waitForTimeout(900); await m.screenshot({path: 'tex/ed_phone.jpg', type: 'jpeg', quality: 92}); await b.close();
})();
