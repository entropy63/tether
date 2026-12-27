// Behaviour and pictures of the phone controls: node app/ui-test/tray.js [picture folder]
"use strict";
const assert = require("assert/strict");
const fs = require("fs");
const path = require("path");
const { open, launch } = require("./harness");

const OUT = process.argv[2] || "/tmp/pc-tray-shots";
const HERE = { sync: { paired: true, connected: true }, sound: true, phones: { phones: [{ id: "p1" }] } };
const tests = [];
const test = (name, config, run) => tests.push({ name, config, run });

const settle = (page) => page.evaluate(() => new Promise((r) => setTimeout(r, 30)));
const calls = (page, cmd) => page.evaluate((c) => window.__mock.named(c).map((x) => x.args), cmd);
const shows = (page, id) => page.locator("#" + id).isVisible();
const text = (page, id) => page.textContent("#" + id);
const off = (page, id) => page.isDisabled("#" + id);
const click = async (page, sel) => {
  await page.click(sel);
  await settle(page);
};
const emit = async (page, name) => {
  await page.evaluate((n) => window.__mock.emit(n), name);
  await settle(page);
};

test("nothing is asked until the icon is clicked", HERE, async (page) => {
  assert.deepEqual(await calls(page, "tray_state"), []);
  assert.ok(!(await shows(page, "tray")));
  await emit(page, "tray-changed");
  assert.deepEqual(await calls(page, "tray_state"), []);
});

test("it shows the phone, tells its height and takes the keyboard", { ...HERE, battery: 82 }, async (page) => {
  await emit(page, "tray-show");
  assert.ok(await shows(page, "tray"));
  assert.ok(!(await page.locator("main.pop").isVisible()));
  assert.equal(await text(page, "t-name"), "Galaxy S23 Ultra");
  assert.equal(await text(page, "t-state"), "Connected · Battery 82%");
  const [{ height }] = await calls(page, "tray_fit");
  assert.ok(height > 380 && height < 520, String(height));
  // Keys reach the page, and no ring is drawn until the keyboard is used.
  assert.equal(await page.evaluate(() => document.activeElement.id), "tray");
  assert.equal(await page.evaluate(() => getComputedStyle(document.activeElement).outlineStyle), "none");
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.matches("#tray button:focus-visible")), true);
  assert.equal(await text(page, "t-pct"), "40%");
});

test("an older phone app: no battery is shown, a sent file says to tap Transfer",
  { ...HERE, oldPhone: true }, async (page) => {
    await emit(page, "tray-show");
    assert.equal(await text(page, "t-state"), "Connected");
    await click(page, "#t-send");
    assert.match(await text(page, "t-note"), /tap Transfer/);
    assert.ok(!(await shows(page, "t-file")));
  });

test("the keys and the volume reach the phone", HERE, async (page) => {
  await emit(page, "tray-show");
  for (const id of ["t-prev", "t-play", "t-next", "t-mute"]) await click(page, "#" + id);
  await page.focus("#t-vol");
  await page.keyboard.press("ArrowRight");
  await settle(page);
  assert.deepEqual((await calls(page, "phone_sound_do")).map((a) => a.action), [
    { do: "previous" }, { do: "play_pause" }, { do: "next" }, { do: "set_muted", muted: true },
    { do: "set_volume", percent: 41 },
  ]);
});

test("the switches, Reconnect, ring, settings and history", HERE, async (page) => {
  await emit(page, "tray-show");
  await click(page, "#t-reconnect");
  await click(page, "#t-audio");
  assert.equal(await page.getAttribute("#t-audio", "aria-checked"), "false");
  assert.ok(!(await shows(page, "t-reconnect")));
  await click(page, "#t-sync");
  assert.equal(await page.getAttribute("#t-sync", "aria-checked"), "false");
  assert.ok(await off(page, "t-send"));
  await click(page, "#t-ring");
  assert.equal(await text(page, "t-note"), "Ringing your phone.");
  await click(page, "#t-settings");
  await click(page, "#t-history");
  assert.equal((await calls(page, "reconnect_now")).length, 1);
  assert.deepEqual(await calls(page, "set_option"), [{ name: "paused", value: true }]);
  assert.deepEqual(await calls(page, "set_clipboard_option"), [{ name: "sync", value: false }]);
  assert.deepEqual(await calls(page, "phones_ring"), [{ id: "p1" }]);
  assert.equal((await calls(page, "tray_settings")).length, 1);
  assert.equal((await calls(page, "tray_history")).length, 1);
});

test("a file on its way: how far, Cancel, then OK", HERE, async (page) => {
  await emit(page, "tray-show");
  await click(page, "#t-send");
  assert.equal(await text(page, "t-file-text"), "Sending holiday.jpg");
  await page.evaluate(() => Object.assign(window.__mock.sending, { state: "moving", done: 400 }));
  await emit(page, "tray-changed");
  assert.equal(await text(page, "t-file-text"), "Sending holiday.jpg, 40%");
  assert.ok(await shows(page, "t-file-bar"));
  await click(page, "#t-file-stop");
  assert.equal(await text(page, "t-file-text"), "Stopped sending holiday.jpg");
  assert.equal(await text(page, "t-file-stop"), "OK");
  await click(page, "#t-file-stop");
  assert.ok(!(await shows(page, "t-file")));
});

test("with the phone away, its controls are grey and say why", { sync: { paired: true, connected: false } },
  async (page) => {
    await emit(page, "tray-show");
    assert.equal(await text(page, "t-state"), "Not connected");
    assert.equal(await text(page, "t-why"), "Phone not connected.");
    for (const id of ["t-prev", "t-play", "t-next", "t-mute", "t-vol", "t-ring", "t-send"]) {
      assert.ok(await off(page, id), id);
    }
    assert.equal(await page.evaluate(() => document.activeElement.id), "tray");
  });

test("Esc closes it, and closing puts the history back", HERE, async (page) => {
  await emit(page, "tray-show");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Delete"); // the history's keys are not listening
  await settle(page);
  assert.equal((await calls(page, "popup_hide")).length, 1);
  assert.deepEqual(await calls(page, "clip_remove"), []);
  await emit(page, "popup-open");
  assert.ok(!(await shows(page, "tray")));
  assert.ok(await page.locator("main.pop").isVisible());
});

test("from the phone controls to the history, ready to type", HERE, async (page) => {
  await emit(page, "tray-show");
  await emit(page, "popup-open");
  await emit(page, "popup-show");
  assert.ok(await page.locator("main.pop").isVisible());
  assert.equal(await page.evaluate(() => document.activeElement.id), "q");
});

(async () => {
  const browser = await launch();
  let failed = 0;
  for (const t of tests) {
    const page = await open(browser, "popup.html", { config: t.config, viewport: { width: 340, height: 600 } });
    try {
      await t.run(page);
      assert.deepEqual(page.problems, []);
      console.log("ok    " + t.name);
    } catch (e) {
      failed += 1;
      console.log("FAIL  " + t.name + "\n" + e.stack);
    }
    await page.context().close();
  }
  for (const scheme of ["dark", "black", "light"]) {
    fs.mkdirSync(path.join(OUT, scheme), { recursive: true });
    for (const [name, config] of [
      ["tray", { ...HERE, battery: 82 }],
      ["tray-away", { sync: { paired: true, connected: false } }],
      ["tray-sending", HERE],
    ]) {
      const page = await open(browser, "popup.html", { config, scheme, scale: 2, viewport: { width: 340, height: 600 } });
      await emit(page, "tray-show");
      if (name === "tray-sending") {
        await click(page, "#t-send");
        await page.evaluate(() => Object.assign(window.__mock.sending, { state: "moving", done: 400 }));
        await emit(page, "tray-changed");
      }
      const { height } = (await calls(page, "tray_fit")).at(-1);
      await page.setViewportSize({ width: 340, height });
      await page.evaluate(() => document.activeElement.blur());
      await page.screenshot({ path: path.join(OUT, scheme, name + ".png") });
      await page.context().close();
    }
  }
  await browser.close();
  console.log("pictures in " + OUT);
  console.log(failed ? failed + " failed" : "all " + tests.length + " passed");
  process.exit(failed ? 1 : 0);
})();
