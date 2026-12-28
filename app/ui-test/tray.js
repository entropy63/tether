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

const TWO = { sync: { paired: true, connected: true }, sound: true, phones: { phones: [{ id: "p1" }, { id: "t1" }] }, devices: [
  { id: "p1", name: "Phone", connected: true }, { id: "t1", name: "Tablet", connected: true }] };

test("one device: no arrow and the words of before", HERE, async (page) => {
  await emit(page, "tray-show");
  assert.ok(!(await shows(page, "t-pick")));
  assert.match(await text(page, "t-ring"), /Ring my phone/);
  assert.ok(!(await shows(page, "t-playing")));
});

test("two devices: the one chosen stays, and every press names it", TWO, async (page) => {
  await emit(page, "tray-show");
  assert.equal(await text(page, "t-name"), "Phone");
  await page.focus("#t-pick");
  await page.keyboard.press("Enter");
  await settle(page);
  assert.deepEqual(await page.$$eval("#t-devices-rows button", (b) => b.map((x) => x.textContent)),
    ["PhoneConnected", "TabletConnected"]);
  await page.locator("#t-devices-rows button").nth(1).click();
  await settle(page);
  assert.deepEqual(await calls(page, "tray_choose"), [{ id: "t1" }]);
  assert.equal(await text(page, "t-name"), "Tablet");
  assert.match(await text(page, "t-ring"), /Ring Tablet/);
  // The phone starts to play: one line, nothing else moves.
  await page.evaluate(() => { window.__mock.playing = "p1"; });
  await emit(page, "tray-changed");
  assert.equal(await text(page, "t-name"), "Tablet");
  assert.equal(await text(page, "t-playing-text"), "Phone is playing.");
  await click(page, "#t-next");
  await click(page, "#t-ring");
  assert.deepEqual((await calls(page, "phone_sound_do")).map((a) => a.id), ["t1"]);
  assert.deepEqual(await calls(page, "phones_ring"), [{ id: "t1" }]);
  assert.equal(await text(page, "t-note"), "Ringing Tablet.");
  await click(page, "#t-playing-show");
  assert.equal(await text(page, "t-name"), "Phone");
});

test("a press goes to the device shown even if another is the first by now", TWO, async (page) => {
  await emit(page, "tray-show");
  await page.evaluate(() => window.__mock.devices.reverse());
  await emit(page, "tray-changed");
  assert.equal(await text(page, "t-name"), "Phone");
  await click(page, "#t-play");
  assert.deepEqual((await calls(page, "phone_sound_do")).map((a) => a.id), ["p1"]);
});

test("two devices: Escape closes the list first, and the keyboard goes back to the name", TWO, async (page) => {
  await emit(page, "tray-show");
  await page.focus("#t-pick");
  await page.keyboard.press("Enter");
  await settle(page);
  assert.equal(await page.getAttribute("#t-pick", "aria-expanded"), "true");
  assert.equal(await page.evaluate(() => document.activeElement.textContent), "PhoneConnected");
  await page.keyboard.press("Escape");
  await settle(page);
  assert.ok(!(await shows(page, "t-devices")));
  assert.equal(await page.evaluate(() => document.activeElement.id), "t-pick");
  assert.deepEqual(await calls(page, "popup_hide"), []);
  await page.keyboard.press("Escape");
  assert.equal((await calls(page, "popup_hide")).length, 1);
});

test("two devices: the one shown is named where it is away",
  { ...TWO, devices: [TWO.devices[0], { id: "t1", name: "Tablet", connected: false }] }, async (page) => {
    await page.evaluate(() => { window.__mock.chosen = "t1"; });
    await emit(page, "tray-show");
    assert.equal(await text(page, "t-state"), "Not connected");
    assert.equal(await text(page, "t-why"), "Tablet is not connected.");
    assert.equal(await text(page, "t-sync-state"), "On, waiting for Tablet");
    assert.equal(await text(page, "t-audio-state"), "Galaxy S23 Ultra: Connected");
    assert.ok(await off(page, "t-ring"));
  });

test("an answer for the device from before does not bring it back", TWO, async (page) => {
  await emit(page, "tray-show");
  // Asked for the phone just before the tablet is chosen, and answered long after.
  await page.evaluate(() => { window.__mock.slow.tray_state = [120]; window.__mock.emit("tray-changed"); });
  await page.click("#t-pick");
  await page.locator("#t-devices-rows button").nth(1).click();
  await page.waitForTimeout(200);
  assert.equal(await text(page, "t-name"), "Tablet");
});

test("two devices: the file is chosen first, then who gets it",
  { ...TWO, devices: [TWO.devices[0], { id: "t1", name: "Tablet", connected: false }] }, async (page) => {
    await emit(page, "tray-show");
    await click(page, "#t-send");
    assert.equal(await text(page, "t-devices-title"), "Send to");
    assert.deepEqual(await page.$$eval("#t-devices-rows button", (b) => b.map((x) => x.textContent)),
      ["PhoneConnected", "TabletGets it when it is back"]);
    assert.ok(!(await shows(page, "t-file")), "nothing is sent yet");
    await page.locator("#t-devices-rows button").nth(1).click();
    await settle(page);
    assert.deepEqual(await calls(page, "tray_send_to"), [{ id: "t1" }]);
    assert.equal(await text(page, "t-file-text"), "Waiting for Tablet to come back");
    await page.evaluate(() => Object.assign(window.__mock.sending, { state: "moving", done: 400, there: true }));
    await emit(page, "tray-changed");
    assert.equal(await text(page, "t-file-text"), "Sending holiday.jpg to Tablet, 40%");
    assert.equal(await text(page, "t-name"), "Phone", "sending does not change the device shown");
  });

test("the shown device comes first in Send to, and Cancel sends nothing", TWO, async (page) => {
  await page.evaluate(() => { window.__mock.chosen = "t1"; });
  await emit(page, "tray-show");
  await click(page, "#t-send");
  assert.match(await page.textContent("#t-devices-rows button"), /^Tablet/);
  await click(page, "#t-devices-cancel");
  assert.deepEqual(await calls(page, "tray_send_to"), [{ id: null }]);
  assert.ok(!(await shows(page, "t-devices")));
});

test("Send to closes with Escape too, and an older app says where to tap", { ...TWO, oldPhone: true }, async (page) => {
  await emit(page, "tray-show");
  await click(page, "#t-send");
  await page.keyboard.press("Escape");
  await settle(page);
  assert.ok(!(await shows(page, "t-devices")));
  assert.equal(await page.evaluate(() => document.activeElement.id), "t-send");
  assert.deepEqual(await calls(page, "tray_send_to"), [{ id: null }]);
  assert.deepEqual(await calls(page, "popup_hide"), []);
  await click(page, "#t-send");
  assert.equal(await page.evaluate(() => document.activeElement.textContent), "PhoneConnected");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await settle(page);
  assert.equal(await text(page, "t-note"), "On Tablet, open Tether, Clipboard, and tap Transfer.");
  assert.ok(!(await shows(page, "t-file")));
});

test("a file can be sent to the one that is there while the one shown is away",
  { ...TWO, devices: [{ id: "t1", name: "Tablet", connected: false }, TWO.devices[0]] }, async (page) => {
    await emit(page, "tray-show");
    assert.equal(await text(page, "t-name"), "Tablet");
    assert.ok(!(await off(page, "t-send")));
    await click(page, "#t-send");
    await page.locator("#t-devices-rows button").nth(1).click();
    await settle(page);
    assert.equal(await text(page, "t-file-text"), "Sending holiday.jpg to Phone");
    await page.evaluate(() => Object.assign(window.__mock.sending, { state: "done", done: 1000 }));
    await emit(page, "tray-changed");
    assert.equal(await text(page, "t-file-text"), "Sent holiday.jpg to Phone");
    await click(page, "#t-sync");
    assert.ok(await off(page, "t-send"));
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
      ["tray-two", { ...TWO, battery: 82 }],
      ["tray-menu", { ...TWO, battery: 82, devices: [TWO.devices[0],
        { id: "t1", name: "Workshop computer upstairs tablet two", connected: false }] }],
      ["tray-menu-eight", { ...TWO, devices: Array.from({ length: 8 }, (_, i) => (
        { id: "d" + i, name: "Device " + (i + 1), connected: i % 2 === 0 })) }],
      ["tray-send-to", { ...TWO, battery: 82, devices: [TWO.devices[0],
        { id: "t1", name: "Workshop computer upstairs tablet two", connected: false }] }],
      ["tray-sending-two", TWO],
      ["tray-waiting-two", { ...TWO, devices: [TWO.devices[0], { id: "t1", name: "Tablet", connected: false }] }],
      ["tray-playing", { ...TWO, playing: "t1", devices: [TWO.devices[0],
        { id: "t1", name: "Workshop computer upstairs tablet two", connected: true }] }],
      ["tray-two-away", { ...TWO, devices: [
        { id: "t1", name: "Workshop computer upstairs tablet two", connected: false }, { ...TWO.devices[0], connected: false }] }],
    ]) {
      const page = await open(browser, "popup.html", { config, scheme, scale: 2, viewport: { width: 340, height: 600 } });
      await emit(page, "tray-show");
      if (name.startsWith("tray-menu")) await click(page, "#t-pick");
      if (name === "tray-send-to" || name.endsWith("ing-two")) await click(page, "#t-send");
      if (name.endsWith("ing-two")) {
        await page.locator("#t-devices-rows button").nth(1).click();
        await settle(page);
      }
      if (name === "tray-sending-two") {
        await page.evaluate(() => Object.assign(window.__mock.sending, { state: "moving", done: 400 }));
        await emit(page, "tray-changed");
      }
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
  const away = { kind: "file", file_count: 1, file_bytes: 219136, from_phone: true, away: true };
  const history = [
    { text: "The train leaves at 9:40 from platform 3", copied_ms: Date.now() - 120000 },
    { ...away, text: "Plan.pdf", home: "Tablet", home_there: false },
    { ...away, text: "Tickets.pdf", home: "Phone", home_there: true },
    { ...away, text: "Notes.pdf", home: "Phone", home_there: true, transfer: { state: "waiting", done: 0, total: 1 } },
    { ...away, text: "Map.pdf", home: "Workshop computer upstairs tablet two", home_there: false },
    { ...away, text: "Older.pdf" },
  ];
  for (const scheme of ["dark", "black", "light"]) {
    const sync = { on: true, paired: true, connected: true, several: true };
    const page = await open(browser, "popup.html",
      { config: { sync, history }, scheme, scale: 2, viewport: { width: 420, height: 560 } });
    await settle(page);
    await page.screenshot({ path: path.join(OUT, scheme, "clipboard-two.png") });
    await page.context().close();
  }
  await browser.close();
  console.log("pictures in " + OUT);
  console.log(failed ? failed + " failed" : "all " + tests.length + " passed");
  process.exit(failed ? 1 : 0);
})();
