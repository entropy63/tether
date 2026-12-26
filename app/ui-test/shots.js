// Screenshots of every state, dark, black and light: node app/ui-test/shots.js [out folder]
"use strict";
const fs = require("fs");
const path = require("path");
const { open, launch } = require("./harness");

const OUT = process.argv[2] || "/home/user/specs/ui-shots";
const settle = (page) => page.evaluate(() => new Promise((r) => setTimeout(r, 200)));
const keys = async (page, ...list) => {
  for (const k of list) await page.keyboard.press(k);
};
const off = { config: { mask: false } };
const tall = { viewport: { width: 780, height: 600 } };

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
  "pc-set-general": ["index.html", tall, (p) => p.click('[data-page="general"]')],
  "pc-set-general-narrow": ["index.html", { viewport: { width: 680, height: 440 } },
    (p) => p.click('[data-page="general"]')],
  "pc-screenbar": ["screenbar.html", {}, async () => {}],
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
