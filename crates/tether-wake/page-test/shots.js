// Drives the real page of `tether-wake --try` in a hidden browser: checks every state
// and takes pictures. Nothing is ever sent and nothing outside this computer is asked.
// Usage: node shots.js tether-wake.exe <folder for the pictures>   (needs playwright)
'use strict';
const {spawn} = require('child_process');
const {chromium} = require('playwright');
const fs = require('fs'), path = require('path');
const [program, out] = process.argv.slice(2);
const PORT = 47931, SITE = `http://127.0.0.1:${PORT}`;
const wait = ms => new Promise(r => setTimeout(r, ms));
let failed = 0;
const check = (what, good) => { if (!good) failed++; console.log((good ? 'ok   ' : 'FAIL ') + what); };

async function helper(play) {
  const child = spawn(program, ['--try', String(PORT), play], {windowsHide: true, stdio: 'ignore'});
  for (let i = 0; i < 50; i++) {
    try { await fetch(SITE + '/state'); return child; } catch { await wait(100); }
  }
  throw Error('it did not start');
}
const stop = child => new Promise(r => { child.on('exit', r); child.kill(); });

(async () => {
  const browser = await chromium.launch({headless: true});
  const shots = [];
  for (const colorScheme of ['dark', 'light']) {
    const context = await browser.newContext({viewport: {width: 390, height: 844}, deviceScaleFactor: 2, colorScheme});
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', e => errors.push(String(e)));
    page.on('console', m => { if (m.type() === 'error' && !/Failed to load resource/.test(m.text())) errors.push(m.text()); });
    const say = text => page.waitForFunction(t => document.querySelector('#say').textContent === t, text, {timeout: 25000});
    const shot = async name => {
      await wait(150);
      const file = path.join(out, `${shots.length}.png`);
      await page.screenshot({path: file});
      shots.push({name: `${name}, ${colorScheme}`, file});
      const seen = await page.evaluate(() => {
        const b = document.querySelector('button').getBoundingClientRect();
        return {height: b.height, bottom: b.bottom, wide: document.documentElement.scrollWidth <= innerWidth, high: innerHeight};
      });
      check(`${name}, ${colorScheme}: button and width`, seen.height >= 72 && seen.bottom <= seen.high && seen.wide);
    };

    // Checking: the first answer is held back.
    let child = await helper('never');
    let release;
    const held = new Promise(r => release = r);
    await page.route('**/state', async route => { await held; await route.continue(); });
    await page.goto(SITE);
    await shot('Checking');
    release();
    await say('Not answering. It is asleep, off, or Tether is closed.');
    await page.unroute('**/state');
    await shot('Not answering');
    // By keyboard. The pretend clock runs ten times as fast: 90 s are 9.
    await page.keyboard.press('Tab');
    check('the keyboard finds the button', await page.evaluate(() => document.activeElement.tagName === 'BUTTON'));
    await page.keyboard.press('Enter');
    await say('It did not answer. If it is shut down or unplugged, only its power button helps.');
    await page.evaluate(() => document.activeElement.blur());
    await shot('No answer');
    await stop(child);
    await page.click('button');
    await say('No connection to the computer that stays at home. Is Tailscale on?');
    await shot('No connection');

    child = await helper('wakes');
    await page.goto(SITE);
    await say('Not answering. It is asleep, off, or Tether is closed.');
    let asked = 0;
    page.on('request', r => { if (r.url().endsWith('/state')) asked++; });
    await wait(5000);
    check('no more than one question in 10 s while nothing happens', asked <= 1);
    asked = 0;
    await page.click('button');
    await wait(5000);
    check('every 2 s while waking', asked === 2);
    await shot('Waking');
    await say('On. Tether answers.');
    await shot('On');
    const tree = await page.locator('main').ariaSnapshot();
    check('screen readers: status and button', /status/.test(tree) && /button "Wake PC"/.test(tree));
    check('no errors, nothing blocked: ' + errors.join(' | '), !errors.length);
    await stop(child);
    await context.close();
  }

  // Small, wide, calm motion.
  const child = await helper('wakes');
  for (const [width, height] of [[360, 640], [420, 900], [1280, 800], [740, 360]]) {
    const page = await browser.newPage({viewport: {width, height}, reducedMotion: 'reduce'});
    await page.goto(SITE);
    const good = await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.querySelector('button').getBoundingClientRect().height >= 72);
    check(`${width} x ${height}`, good);
    if (width === 1280) { const file = path.join(out, 'wide.png'); await page.screenshot({path: file}); }
    await page.click('button');
    check('calm motion', await page.evaluate(() => getComputedStyle(document.querySelector('.fill')).transitionDuration === '0s'));
    // Hidden: no questions at all.
    if (width === 360) {
      let asked = 0;
      await wait(1500);
      await page.evaluate(() => {
        Object.defineProperty(document, 'hidden', {value: true, configurable: true});
        document.dispatchEvent(new Event('visibilitychange'));
      });
      page.on('request', () => asked++);
      await wait(4500);
      check('nothing is asked while hidden', asked === 0);
      await page.evaluate(() => { delete document.hidden; document.dispatchEvent(new Event('visibilitychange')); });
      await wait(500);
      check('asked at once when shown again', asked === 1);
    }
    await page.close();
  }
  await stop(child);

  const sheet = await browser.newPage({viewport: {width: 6 * 280 + 20, height: 1240}});
  const half = scheme => shots.filter(s => s.name.endsWith(scheme)).map(s =>
    `<figure><img src="data:image/png;base64,${fs.readFileSync(s.file).toString('base64')}"><figcaption>${s.name}</figcaption></figure>`).join('');
  await sheet.setContent(`<style>body{margin:10px;background:#888;font:14px system-ui}div{display:flex}figure{margin:10px;width:260px}img{width:260px;display:block}figcaption{padding:6px 0;color:#fff}</style><div>${half('dark')}</div><div>${half('light')}</div>`);
  await sheet.waitForFunction(() => [...document.images].every(i => i.complete));
  await sheet.screenshot({path: path.join(out, 'states.png'), fullPage: true});
  await browser.close();
  console.log(failed ? failed + ' failed' : 'all good');
  process.exit(failed ? 1 : 0);
})().catch(e => { console.error(e); process.exit(1); });
