// the real words, cuts and frame path of the demo clip, out of its page
const { chromium } = require('playwright'); const fs = require('fs');
(async () => { const b = await chromium.launch(); const p = await b.newPage(); await p.goto('file://' + process.argv[2]); await p.waitForFunction(() => typeof plan !== 'undefined' && plan && plan.of, null, {timeout: 40000});
  const d = await p.evaluate(() => ({words: about.words, sentences: about.sentences, seconds: about.seconds, plan: JSON.parse(JSON.stringify(plan))})); fs.writeFileSync(process.argv[3], JSON.stringify(d)); console.log(Object.keys(d.plan), JSON.stringify(d.plan).slice(0, 1500)); await b.close(); })();
