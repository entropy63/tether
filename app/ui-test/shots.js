// Screenshots of every state, dark, black and light: node app/ui-test/shots.js <out folder>
"use strict";
const fs = require("fs");
const path = require("path");
const { open, launch } = require("./harness");

const OUT = process.argv[2];
if (!OUT) {
  console.error("Say where the pictures go: node app/ui-test/shots.js <out folder>");
  process.exit(1);
}
const settle = (page) => page.evaluate(() => new Promise((r) => setTimeout(r, 200)));
const keys = async (page, ...list) => {
  for (const k of list) await page.keyboard.press(k);
};
const off = { config: { mask: false } };
const tall = { viewport: { width: 780, height: 600 } };

const MINUTE = 60000;
const LINES = [
  ["set the volume to 30, the last of 5 like it", 2], ["opened Spotify", 3], ["sent holiday.jpg to the phone", 41],
  ["asked to send id_rsa to the phone; it was not sent", 42], ["set a timer: shut down in 30 minutes", 60],
  ["looked through the clipboard history, 14 times", 60 * 26],
].map(([words, ago]) => ({ words: "Claude " + words, at: Date.now() - ago * MINUTE }));
const TIMER = { number: 1, then: "shut down", at: new Date().setHours(23, 0, 0, 0) };

// The page Stats after a minute of its own clock, with `rise` more load in the last half.
const stats = (rise, change) => async (p) => {
  await p.clock.install();
  await p.evaluate(([up, more]) => {
    const { calm } = window.__mock;
    const now = { ...calm, ...more };
    let n = 0;
    window.__mock.look = () => {
      n += 1;
      const wave = Math.sin(n / 3) * 3 + Math.sin(n / 1.7) * 2;
      const load = (v) => v == null ? v : Math.max(1, Math.min(100, Math.round(up && n < 45 ? v / 4 + wave : v + wave)));
      const speed = (v) => v == null ? v : Math.round(v * (1 + wave / 6));
      const heat = (v) => v == null ? v : Math.round(up && n < 45 ? v - 40 + n / 2 : v);
      return { seen: true, stats: { ...now, cpu_percent: load(now.cpu_percent), cpu_celsius: heat(now.cpu_celsius),
        net_down: speed(now.net_down), net_up: speed(now.net_up),
        gpus: now.gpus.map((g) => ({ ...g, percent: load(g.percent), celsius: heat(g.celsius) })) } };
    };
  }, [rise, change || {}]);
  await p.click('[data-page="stats"]');
  for (let i = 0; i < 280; i++) await p.clock.runFor(250);
};
const G = 1024 ** 3;
const gpu = (name, percent, celsius, used, total) => ({ name, percent, celsius, memory: total ? { used: used * G, total: total * G } : null });
const HOT = { cpu_percent: 94, cpu_mhz: 4900, cpu_celsius: 96, gpus: [gpu("NVIDIA GeForce RTX 4070", 90, 84, 11, 12)] };
const MUCH = { cpu_celsius: null, gpus: [gpu("NVIDIA GeForce RTX 4070", 41, 58, 3, 12), gpu("Intel UHD Graphics 770", 2, null)],
  disks: ["C:", "D:", "E:", "F:", "G:", "H:"].map((name, i) => ({ name, space: i === 2 ? null : { used: (i + 1) * 100 * G, total: 931 * G } })) };
const LITTLE = { cpu_celsius: null, gpus: [], gpu_name: null, gpu_percent: null, gpu_celsius: null,
  disks: [{ name: "C:", space: { used: 305 * G, total: 500 * G } }] };
const all = { viewport: { width: 780, height: 860 } };

const SCHEMES = ["dark", "black", "light"];
const SHOTS = {
  // name: [page, options, what to do first]
  "pc-popup": ["popup.html", off, async () => {}],
  "pc-popup-ticked": ["popup.html", off, async (p) => {
    await p.locator(".row").nth(0).hover();
    await p.locator(".row").nth(0).locator(".ck").click();
    await p.locator(".row").nth(5).locator(".ck").click();
    await p.mouse.move(399, 1);
  }],
  "pc-popup-hover": ["popup.html", off, (p) => p.locator(".row").nth(0).hover()],
  "pc-popup-keys": ["popup.html", off, (p) => keys(p, "ArrowDown", "ArrowDown", "ArrowDown")],
  "pc-popup-keys-text": ["popup.html", off, (p) => keys(p, "ArrowDown")],
  "pc-popup-hidden": ["popup.html", {}, async () => {}],
  "pc-popup-saved": ["popup.html", {}, (p) => keys(p, "Tab")],
  "pc-popup-add": ["popup.html", {}, async (p) => {
    await keys(p, "Tab");
    await p.click("#add-open");
    await p.fill("#add-title", "Home address");
    await p.fill("#add-text", "Flat 12, Al Olaya Street, Riyadh");
  }],
  "pc-popup-empty": ["popup.html", { config: { scenario: "empty" } }, async () => {}],
  "pc-popup-search": ["popup.html", { config: { history: [
    { kind: "file", text: "invoice-december.pdf", file_count: 1, file_bytes: 219136, copied_ms: Date.now() - 7200000 },
    { text: "Invoice total 1,240.00 SAR, due 31 Dec", copied_ms: Date.now() - 3 * 86400000 },
  ] } }, (p) => p.keyboard.type("invoice")],
  "pc-popup-locked": ["popup.html", { config: { scenario: "locked" } }, async () => {}],
  "pc-popup-damaged": ["popup.html", { config: { problem: "damaged" } }, async () => {}],
  "pc-popup-devices": ["popup.html", { config: { mask: false, sync: { paired: true, connected: true, names: ["Galaxy Tab", "Galaxy S23"],
    several: true }, history: [
    { text: "Meeting moved to Thursday, 15:30 in the small room", from_phone: true, from: "Galaxy Tab", copied_ms: Date.now() - 2 * MINUTE },
    { text: "github.com/example/tether/releases", copied_ms: Date.now() - 9 * MINUTE },
    { text: "12 Example Street, Sampletown", from_phone: true, from: "Galaxy S23", copied_ms: Date.now() - 14 * MINUTE },
    { kind: "file", text: "invoice-december.pdf", file_count: 1, file_bytes: 219136, from_phone: true, from: "Galaxy Tab",
      copied_ms: Date.now() - 70 * MINUTE },
  ] } }, async () => {}],
  "pc-popup-toast": ["popup.html", off, (p) => p.locator(".row").nth(2).locator(".save").click()],
  "pc-set-clip": ["index.html", tall, async () => {}],
  "pc-set-clip-kept": ["index.html", { ...tall, config: { oldUntil: new Date(2027, 0, 16, 12).getTime() } }, async () => {}],
  "pc-set-clip-kept-delete": ["index.html", { ...tall, config: { oldUntil: new Date(2027, 0, 16, 12).getTime() } },
    (p) => p.click("#old-clip-delete")],
  "pc-set-clip-kept-back": ["index.html", { ...tall, config: { oldUntil: new Date(2027, 0, 16, 12).getTime() } },
    (p) => p.click("#old-clip-back")],
  "pc-set-clip-after": ["index.html", { ...tall, config: {
    oldUntil: new Date(2027, 0, 20, 12).getTime(), afterUntil: new Date(2027, 0, 20, 12).getTime(),
  } }, async () => {}],
  "pc-set-clip-waits": ["index.html", { ...tall, config: { oldUntil: new Date(2027, 0, 16, 12).getTime(), backWaits: true } },
    async (p) => { await p.click("#old-clip-back"); await p.click("#confirm-now"); }],
  "pc-set-clip-window": ["index.html", {}, async () => {}],
  "pc-set-keys": ["index.html", tall, (p) => p.click('[data-page="shortcuts"]')],
  "pc-set-keys-recording": ["index.html", tall, async (p) => {
    await p.click('[data-page="shortcuts"]');
    await p.click("#change");
  }],
  "pc-set-keys-waiting": ["index.html", { ...tall, config: { winvWaiting: true } },
    (p) => p.click('[data-page="shortcuts"]')],
  "pc-set-keys-confirm": ["index.html", tall, async (p) => {
    await p.click('[data-page="shortcuts"]');
    await p.click("#winv");
  }],
  "pc-set-audio": ["index.html", tall, (p) => p.click('[data-page="audio"]')],
  "pc-set-stats": ["index.html", tall, stats(false)],
  "pc-set-stats-hot": ["index.html", tall, stats(true, HOT)],
  "pc-set-stats-much": ["index.html", all, stats(false, MUCH)],
  "pc-set-stats-little": ["index.html", tall, stats(false, LITTLE)],
  "pc-set-stats-narrow": ["index.html", { viewport: { width: 680, height: 440 } }, stats(true, HOT)],
  "pc-set-stats-large": ["index.html", { viewport: { width: 1500, height: 900 } }, stats(false)],
  "pc-set-stats-old": ["index.html", tall, async (p) => {
    await stats(false)(p);
    await p.evaluate(() => { window.__mock.look = { seen: true, stats: null }; });
    await p.clock.runFor(1500);
  }],
  "pc-set-stats-failed": ["index.html", tall, async (p) => {
    await p.evaluate(() => { window.__mock.look = { seen: true, stats: null }; });
    await p.click('[data-page="stats"]');
  }],
  "pc-set-claude": ["index.html", tall, (p) => p.click('[data-page="claude"]')],
  "pc-set-claude-on": ["index.html", { ...tall, config: { claude: { on: true, clipboard: true } } },
    (p) => p.click('[data-page="claude"]')],
  // All of it in one picture, taller than the window ever is.
  "pc-set-claude-all": ["index.html", { viewport: { width: 780, height: 1180 }, config: {
    claude: { on: true, power: true }, claudeFailed: true, claudeLines: LINES, claudeTimer: TIMER } }, (p) => p.click('[data-page="claude"]')],
  "pc-set-claude-lines": ["index.html", { ...tall, config: { claude: { on: true }, claudeLines: LINES } }, async (p) => {
    await p.click('[data-page="claude"]');
    await p.locator("#cl-lines li").last().scrollIntoViewIfNeeded();
  }],
  "pc-set-claude-narrow": ["index.html", { viewport: { width: 680, height: 440 }, config: { claude: { on: true } } },
    (p) => p.click('[data-page="claude"]')],
  "pc-set-claude-timer": ["index.html", { ...tall, config: {
    claude: { on: true, power: true }, claudeLines: LINES, claudeTimer: TIMER } }, async (p) => {
    await p.click('[data-page="claude"]');
    await p.locator("#cl-lines li").last().scrollIntoViewIfNeeded();
  }],
  "pc-set-claude-timer-narrow": ["index.html", { viewport: { width: 680, height: 440 }, config: {
    claude: { on: true, power: true }, claudeLines: LINES, claudeTimer: TIMER } }, async (p) => {
    await p.click('[data-page="claude"]');
    await p.locator("#cl-timer").scrollIntoViewIfNeeded();
  }],
  "pc-set-general": ["index.html", tall, (p) => p.click('[data-page="general"]')],
  "pc-set-general-narrow": ["index.html", { viewport: { width: 680, height: 440 } },
    (p) => p.click('[data-page="general"]')],
  // What phones do with the screen, beside the page for Claude.
  "pc-set-phones-shapes-narrow": ["index.html", { viewport: { width: 680, height: 440 }, config: {
    claude: { on: true }, phones: { shape: true, shapeSizes: true,
      note: "Windows kept a display scale of 150% on this screen. You can change it in Windows\u2019 display settings." } } },
  async (p) => {
    await p.click('[data-page="phones"]');
    await p.locator("#ph-forget-shapes").scrollIntoViewIfNeeded();
  }],
  "pc-screenbar": ["screenbar.html", {}, async () => {}],
  "pc-screenbar-shape": ["screenbar.html",
    { config: { phones: { shaped: true } }, viewport: { width: 560, height: 48 } }, (p) => p.waitForSelector("#back:visible")],
  "pc-screenbar-size": ["screenbar.html",
    { config: { phones: { shaped: true, size: [1920, 1080] } }, viewport: { width: 650, height: 48 } },
    (p) => p.waitForSelector("#back:visible")],
  "pc-screenbar-named": ["screenbar.html",
    { config: { phones: { shaped: true, size: [1920, 1080], on: "Generic PnP Monitor" } }, viewport: { width: 800, height: 48 } },
    (p) => p.waitForSelector("#back:visible")],
  "pc-screenbar-note": ["screenbar.html",
    { config: { phones: { watched: false, note: "Windows kept 120 Hz on this screen. You can change it in Windows\u2019 display settings." } }, viewport: { width: 640, height: 64 } },
    (p) => p.waitForSelector("#open:visible")],
  "pc-screenbar-stuck": ["screenbar.html",
    { config: { phones: { shaped: true, watched: false,
      note: "Windows kept a display scale of 150% on the screen \u201cGeneric PnP Monitor\u201d. You can change it in Windows\u2019 display settings." } },
    viewport: { width: 790, height: 64 } }, (p) => p.waitForSelector("#open:visible")],
  "pc-screenbar-left": ["screenbar.html",
    { config: { phones: { shaped: true, watched: false } }, viewport: { width: 640, height: 48 } },
    (p) => p.waitForSelector("#back:visible")],
};

const only = process.argv[3] || "";
const names = Object.keys(SHOTS).filter((name) => name.includes(only));

(async () => {
  const browser = await launch();
  const problems = [];
  for (const scheme of SCHEMES) {
    fs.mkdirSync(path.join(OUT, scheme), { recursive: true });
    for (const [name, [file, options, run]] of Object.entries(SHOTS)) {
      if (!names.includes(name)) continue;
      // 1.5 is the scale the design pictures were taken at.
      const page = await open(browser, file, { ...options, scheme, scale: 1.5 });
      await run(page);
      await settle(page);
      await page.screenshot({ path: path.join(OUT, scheme, name + ".png") });
      problems.push(...page.problems.map((p) => scheme + " " + name + ": " + p));
      await page.context().close();
    }
  }
  await browser.close();
  console.log(names.length * SCHEMES.length + " screenshots in " + OUT);
  if (problems.length) {
    console.log(problems.join("\n"));
    process.exit(1);
  }
})();
