// Opens a page of app/ui in Chromium with the mock in place of Tauri and the app's
// own content security policy. Not part of the app.
"use strict";
const fs = require("fs");
const path = require("path");
const { chromium } = require("playwright");

const UI = path.join(__dirname, "..", "ui");
const CSP = require("../tauri.conf.json").app.security.csp;
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2" };
const SIZES = { "popup.html": { width: 400, height: 600 }, "index.html": { width: 780, height: 500 },
  "screenbar.html": { width: 400, height: 48 } };
const READY = { "popup.html": "popup_ready", "index.html": "window_ready" };

// The scheme "black" is Dark as src/theme.rs opens a window in it.
async function open(browser, file, { config = {}, scheme = "dark", viewport, scale = 1 } = {}) {
  const black = scheme === "black";
  const context = await browser.newContext({
    viewport: viewport || SIZES[file], colorScheme: black ? "dark" : scheme, deviceScaleFactor: scale,
  });
  const page = await context.newPage();
  page.problems = [];
  page.on("pageerror", (e) => page.problems.push("page error: " + e.message));
  page.on("console", (m) => {
    if (m.type() === "error" || m.type() === "warning") page.problems.push("console: " + m.text());
  });
  page.on("dialog", (d) => {
    page.problems.push("native dialog: " + d.type());
    d.dismiss();
  });
  await page.route("http://tether.test/**", (route) => {
    const name = path.basename(new URL(route.request().url()).pathname);
    const full = path.join(UI, name);
    if (!fs.existsSync(full)) return route.fulfill({ status: 404, body: "" });
    return route.fulfill({
      body: fs.readFileSync(full),
      headers: { "content-type": TYPES[path.extname(name)] || "text/plain", "content-security-policy": CSP },
    });
  });
  await page.addInitScript((c) => { window.__MOCK_CONFIG = c; }, black ? { theme: "black", ...config } : config);
  if (black) await page.addInitScript(() => { window.startBlack = true; });
  await page.addInitScript({ path: path.join(__dirname, "mock.js") });
  await page.addInitScript({ path: path.join(__dirname, "phones-mock.js") });
  await page.addInitScript({ path: path.join(__dirname, "camera-mock.js") });
  await page.goto("http://tether.test/" + file);
  if (READY[file]) await page.waitForFunction((c) => window.__mock.named(c).length > 0, READY[file]);
  await page.evaluate(() => document.fonts.ready);
  return page;
}

module.exports = { open, launch: () => chromium.launch() };
