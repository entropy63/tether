// Behaviour and pictures of the Phones page: node app/ui-test/phones.js [picture folder]
"use strict";
const assert = require("assert/strict");
const fs = require("fs");
const path = require("path");
const { open, launch } = require("./harness");

const OUT = process.argv[2] || "/tmp/pc-phones-shots";
const tests = [];
const test = (name, phones, run) => tests.push({ name, phones, run });

const settle = (page) => page.evaluate(() => new Promise((r) => setTimeout(r, 30)));
const calls = (page, cmd) => page.evaluate((c) => window.__mock.named(c).map((x) => x.args), cmd);
const shows = (page, id) => page.locator("#" + id).isVisible();
const buttons = (page) => page.$$eval(".ph-btns button", (b) => b.filter((x) => x.offsetParent).map((x) => x.textContent));
const click = async (page, sel) => {
  await page.click(sel);
  await settle(page);
};
const go = (page) => click(page, '[data-page="phones"]');

test("nothing is asked until the page is opened", {}, async (page) => {
  assert.deepEqual(await page.evaluate(() => window.__mock.calls.filter((c) => c.cmd.startsWith("phones"))), []);
  await go(page);
  assert.deepEqual(await calls(page, "phones_state"), [{ opened: true }]);
  assert.ok(await shows(page, "ph-none"));
  assert.ok(!(await shows(page, "ph-list")));
  assert.deepEqual(await buttons(page), ["Show the code"]);
  assert.ok(!(await shows(page, "ph-qr")));
});

test("the firewall rule is explained before anything is added", {}, async (page) => {
  await go(page);
  await click(page, "#ph-show");
  assert.ok(await shows(page, "ph-explain"));
  assert.match(await page.textContent("#ph-explain"), /for Tether only, on private networks only/);
  assert.ok(!(await shows(page, "ph-qr")));
  assert.deepEqual(await calls(page, "phones_allow"), []);
  assert.deepEqual(await buttons(page), ["Allow and show the code", "Cancel"]);
  assert.equal(await page.evaluate(() => document.activeElement.id), "ph-allow");
  await click(page, "#ph-cancel");
  assert.ok(!(await shows(page, "ph-explain")));
  assert.deepEqual(await buttons(page), ["Show the code"]);
  await click(page, "#ph-show");
  await click(page, "#ph-allow");
  assert.ok(await shows(page, "ph-qr"));
  assert.ok(!(await shows(page, "ph-explain")));
  assert.match(await page.getAttribute("#ph-qr", "src"), /^data:image\/svg\+xml;base64,/);
  assert.ok((await page.evaluate(() => document.getElementById("ph-qr").naturalWidth)) > 0, "the picture loads");
  assert.equal(await page.textContent("#ph-left"), "120 seconds left.");
  assert.deepEqual(await buttons(page), ["New code", "Cancel"]);
});

test("a refused Windows question shows no code", { refuse: true }, async (page) => {
  await go(page);
  await click(page, "#ph-show");
  await click(page, "#ph-allow");
  assert.ok(!(await shows(page, "ph-qr")));
  assert.match(await page.textContent("#ph-error"), /no code is shown/);
  assert.ok(await page.isEnabled("#ph-allow"));
});

test("the code counts down and goes away", { rule: true, seconds: 2 }, async (page) => {
  await go(page);
  await click(page, "#ph-show");
  assert.equal(await page.textContent("#ph-left"), "2 seconds left.");
  await page.evaluate(() => window.__phones.expire());
  await page.waitForTimeout(2300);
  assert.ok(!(await shows(page, "ph-qr")));
  assert.deepEqual(await buttons(page), ["Show the code"]);
});

test("a phone that pairs appears at once, with its name as plain text", { rule: true }, async (page) => {
  await go(page);
  await click(page, "#ph-show");
  await page.evaluate(() => window.__phones.pair({ name: "<img src=x onerror=alert(1)>" }));
  await settle(page);
  assert.equal(await page.textContent(".ph-name"), "<img src=x onerror=alert(1)>");
  assert.equal(await page.$$eval("#ph-list img", (i) => i.length), 0);
  assert.equal(await page.textContent(".ph-row small"), "Paired 24 Dec 2026 \u00b7 Connected");
  assert.ok(!(await shows(page, "ph-qr")));
});

test("removing the last phone offers to remove the rule",
  { rule: true, phones: [{ connected: false }] }, async (page) => {
    await go(page);
    assert.equal(await page.textContent(".ph-row small"), "Paired 24 Dec 2026");
    assert.ok(!(await shows(page, "ph-rule")));
    await click(page, ".ph-remove");
    assert.deepEqual(await calls(page, "phones_remove"), [{ id: "ab".repeat(32) }]);
    assert.ok(await shows(page, "ph-none"));
    assert.ok(await shows(page, "ph-rule"));
    await click(page, "#ph-remove-rule");
    assert.ok(!(await shows(page, "ph-rule")));
  });

test("warnings show only when true", { keyLost: true, publicNetwork: true, phones: [{}] }, async (page) => {
  await go(page);
  for (const id of ["ph-key", "ph-public", "ph-norule"]) assert.ok(await shows(page, id), id);
  await click(page, "#ph-fix");
  assert.ok(await shows(page, "ph-explain"));
});

test("no warnings on a healthy PC", { rule: true, phones: [{}] }, async (page) => {
  await go(page);
  for (const id of ["ph-key", "ph-public", "ph-norule", "ph-rule", "ph-error"]) assert.ok(!(await shows(page, id)), id);
});

test("the lights fields save, and hide without SignalRGB", {}, async (page) => {
  await go(page);
  assert.equal(await page.inputValue("#ph-effect"), "Solid Color");
  assert.equal(await page.inputValue("#ph-color"), "#F6000F");
  await page.fill("#ph-effect", "Neon Shift");
  await page.press("#ph-effect", "Enter");
  await settle(page);
  assert.deepEqual((await calls(page, "phones_set_lights")).at(-1), { effect: "Neon Shift", color: "#F6000F" });
  await page.fill("#ph-effect", " ");
  await page.press("#ph-effect", "Enter");
  await settle(page);
  assert.equal(await page.textContent("#ph-error"), "Type the name of an effect.");
});

test("no lights fields without SignalRGB", { noLights: true }, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "ph-lights")));
});

test("other pages still switch", {}, async (page) => {
  await go(page);
  await click(page, '[data-page="general"]');
  assert.ok(!(await shows(page, "page-phones")));
  assert.equal(await page.textContent("#version"), "0.2.0");
});

(async () => {
  const browser = await launch();
  let failed = 0;
  for (const t of tests) {
    let page;
    try {
      page = await open(browser, "index.html", { config: { phones: t.phones } });
      await t.run(page);
      assert.deepEqual(page.problems, []);
      console.log("ok    " + t.name);
    } catch (e) {
      failed += 1;
      console.log("FAIL  " + t.name + "\n" + (e.stack || e));
    }
    if (page) await page.context().close();
  }
  // Pictures: the page with one paired phone and a code showing.
  for (const scheme of ["dark", "light"]) {
    fs.mkdirSync(path.join(OUT, scheme), { recursive: true });
    for (const [name, config, show, viewport] of [
      ["pc-set-phones", { rule: true, phones: [{}] }, "#ph-show", { width: 780, height: 600 }],
      ["pc-set-phones-full", { rule: true, phones: [{}] }, "#ph-show", { width: 780, height: 820 }],
      ["pc-set-phones-idle", { rule: true, phones: [{}] }, null, { width: 780, height: 600 }],
      ["pc-set-phones-explain", {}, "#ph-show", { width: 780, height: 600 }],
      ["pc-set-phones-narrow", { rule: true, phones: [{}] }, "#ph-show", { width: 680, height: 440 }],
    ]) {
      const page = await open(browser, "index.html", { config: { phones: config }, scheme, viewport, scale: 1.5 });
      await go(page);
      if (show) await click(page, show);
      await page.mouse.move(1, 1);
      await page.screenshot({ path: path.join(OUT, scheme, name + ".png") });
      if (page.problems.length) {
        failed += 1;
        console.log(page.problems.join("\n"));
      }
      await page.context().close();
    }
  }
  await browser.close();
  console.log("pictures in " + OUT);
  console.log(failed ? failed + " failed" : "all " + tests.length + " passed");
  process.exit(failed ? 1 : 0);
})();
