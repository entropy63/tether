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
  "pc-popup-toast": ["popup.html", off, (p) => p.locator(".row").nth(2).locator(".save").click()],
  "pc-set-clip": ["index.html", tall, async () => {}],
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

(async () => {
  const browser = await launch();
  const problems = [];
  for (const scheme of SCHEMES) {
    fs.mkdirSync(path.join(OUT, scheme), { recursive: true });
    for (const [name, [file, options, run]] of Object.entries(SHOTS)) {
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
  console.log(Object.keys(SHOTS).length * SCHEMES.length + " screenshots in " + OUT);
  if (problems.length) {
    console.log(problems.join("\n"));
    process.exit(1);
  }
})();
