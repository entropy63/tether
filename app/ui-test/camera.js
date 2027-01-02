// Behaviour and pictures of the camera, in Settings and in the popup:
// node app/ui-test/camera.js [picture folder]
"use strict";
const assert = require("assert/strict");
const fs = require("fs");
const path = require("path");
const { open, launch } = require("./harness");

// "-" in place of the folder: no pictures. ONLY=words: the tests and pictures with these words in
// their name, SHOTS=1: no tests, SCHEMES=dark: pictures of this theme.
const OUT = process.argv[2] || "/tmp/pc-camera-shots";
const ONLY = process.env.ONLY || "";
const tests = [];
const settings = (name, camera, run) => tests.push({ name, file: "index.html", camera, run });
const popup = (name, camera, run) => tests.push({ name, file: "popup.html", camera, run });

const wait = (page, ms) => page.evaluate((t) => new Promise((r) => setTimeout(r, t)), ms);
const settle = (page) => wait(page, 30);
const calls = (page, cmd) => page.evaluate((c) => window.__mock.named(c).map((x) => x.args), cmd);
const count = async (page, cmd) => (await calls(page, cmd)).length;
const shows = (page, sel) => page.locator(sel).isVisible();
// What is seen, without the spaces of the markup.
const words = async (page, sel) => (await page.innerText(sel)).replace(/\s+/g, " ").trim();
const focus = (page) => page.evaluate(() => document.activeElement.id);
const click = async (page, sel) => {
  await page.click(sel);
  await settle(page);
};
const press = async (page, ...keys) => {
  for (const k of keys) await page.keyboard.press(k);
  await settle(page);
};
const emit = async (page, name) => {
  await page.evaluate((n) => window.__mock.emit(n), name);
  await settle(page);
};
const set = async (page, next, controls) => {
  await page.evaluate(([n, c]) => window.__camera.set(n, c), [next, controls || null]);
  await settle(page);
};
const go = (page) => click(page, '[data-page="phones"]');
// The choices of a group, the chosen one in brackets.
const choices = (page, sel) => page.$$eval(sel + " label", (all) =>
  all.map((l) => (l.querySelector("input").checked ? "[" + l.textContent + "]" : l.textContent)).join(" "));
const pick = (page, sel, name) => click(page, `${sel} label:text-is("${name}")`);
const answer = async (page) => {
  await page.evaluate(() => window.__camera.windows());
  await settle(page);
};

const PHONE = { id: "5f0c", name: "My phone", tablet: false, stands: "ready" };
const TABLET = { id: "a91b", name: "My tablet", tablet: true, stands: "ready" };
const is = (device, stands) => ({ ...device, stands });
const ON = { using: true, devices: [is(PHONE, "on"), TABLET] };
const ZOOMED = { ...ON, controls: { zoom: { now: 240, least: 100, most: 800 },
  part: { x: 386, y: 214, w: 417, h: 417, upright: false } } };
const AUTO = { ...ON, controls: { auto: true, moves: false, lens: "3", zoom: { now: 420, least: 60, most: 3000 },
  part: { x: 143, y: 143, w: 714, h: 714, upright: false } } };
const FIXED = { using: true, chosen: TABLET.id, devices: [PHONE, is(TABLET, "on")], controls: {
  lenses: [{ id: "0", zoom: 100 }], auto: null, moves: false, qualities: [360, 540, 720, 1080],
  zoom: { now: 200, least: 100, most: 400 }, part: { x: 250, y: 250, w: 500, h: 500, upright: false } } };

/* ---------- what the app really says ---------- */

// Written by the app's own code: crates/tether-control/src/camera/host.rs. For each state what
// Settings shows, the popup's line, and the view behind that; "": nothing.
const ANSWERS = require("./camera-answers.json");
const SHOWN = {
  "this PC cannot": [
    "",
    ""],
  "off, as it is at first": [
    "",
    ""],
  "Windows asks": [
    "Waiting for Windows Answer its question to go on. It may be behind this window.",
    ""],
  "on, none is paired": [
    "No phone or tablet is paired Pair one above, then turn on PC camera in Tether on it, in Settings. Remove the camera",
    ""],
  "on, one is paired and not there": [
    "Not at home, or switched off My phone has to be at home, with Tether on. Remove the camera",
    ""],
  "its own switch is off": [
    "Off on the phone Turn on PC camera in Tether on My phone, in Settings. Remove the camera",
    ""],
  "one, ready": [
    "Ready My phone turns on when an app opens “Tether phone camera”. Lens Front Back Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30 Remove the camera",
    "Ready · My phone",
    "Ready · My phone Lens Front Back Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30"],
  "two, one is off": [
    "My phone Ready My tablet Off on the tablet Lens Front Back Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30 Remove the camera",
    "Ready · My phone",
    "Ready · My phone Lens Front Back Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30"],
  "an app opens it": [
    "My phone Ready. The app shows: Connecting to your phone My tablet Off on the tablet Lens Front Back Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30 Remove the camera",
    "Ready · My phone · Connecting to your phone",
    "Ready · My phone Zoom in to move it 1x Lens Front Back Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30"],
  "in use, the front camera": [
    "My phone On. An app on this PC is using its camera. Flip My tablet Off on the tablet Lens Front Back Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30 Remove the camera",
    "On · My phone · 1x",
    "On · My phone Zoom in to move it 1x Lens Front Back Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30"],
  "in use, all of the picture": [
    "My phone On. An app on this PC is using its camera. Flip My tablet Off on the tablet Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K Frames per second Auto 15 24 30 60 Remove the camera",
    "On · My phone · 1x",
    "On · My phone Zoom in to move it 1x Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K Frames per second Auto 15 24 30 60 Switch lens by itself Zoom then changes the lens, as in your phone’s camera."],
  "zoomed in and moved": [
    "My phone On. An app on this PC is using its camera. Flip My tablet Off on the tablet Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K Frames per second Auto 15 24 30 60 Remove the camera",
    "On · My phone · 2.4x",
    "On · My phone Drag to move To the middle 2.4x Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K Frames per second Auto 15 24 30 60 Switch lens by itself Zoom then changes the lens, as in your phone’s camera."],
  "held upright": [
    "My phone On. An app on this PC is using its camera. Flip My tablet Off on the tablet Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K Frames per second Auto 15 24 30 60 Remove the camera",
    "On · My phone · 2.4x",
    "On · My phone Drag to move To the middle 2.4x Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K Frames per second Auto 15 24 30 60 Switch lens by itself Zoom then changes the lens, as in your phone’s camera."],
  "it switches the lens by itself": [
    "My phone On. An app on this PC is using its camera. Flip My tablet Off on the tablet Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30 Remove the camera",
    "On · My phone · 4.2x",
    "On · My phone Always the middle 4.2x Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p Frames per second Auto 15 24 30 Switch lens by itself Moving is off: a new lens would make the picture jump."],
  "a higher quality during a call": [
    "My phone On. An app on this PC is using its camera. Flip My tablet Off on the tablet Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K The app sees it after you open the camera again. Frames per second Auto 15 24 30 60 Remove the camera",
    "On · My phone · 2.4x",
    "On · My phone Drag to move To the middle 2.4x Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K The app sees it after you open the camera again. Frames per second Auto 15 24 30 60 Switch lens by itself Zoom then changes the lens, as in your phone’s camera."],
  "60 pictures a second": [
    "My phone On. An app on this PC is using its camera. Flip My tablet Off on the tablet Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K The app sees it after you open the camera again. Frames per second Auto 15 24 30 60 60 works up to 1080p. Remove the camera",
    "On · My phone · 2.4x",
    "On · My phone Drag to move To the middle 2.4x Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K The app sees it after you open the camera again. Frames per second Auto 15 24 30 60 60 works up to 1080p. Switch lens by itself Zoom then changes the lens, as in your phone’s camera."],
  "the Wi-Fi dropped": [
    "My phone On. The app shows: Reconnecting... Flip My tablet Off on the tablet Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K The app sees it after you open the camera again. Frames per second Auto 15 24 30 60 Remove the camera",
    "On · My phone · Reconnecting...",
    "On · My phone Drag to move To the middle 2.4x Lens Front Back 0.6x 1x 3x Quality 360p 540p 720p 1080p 1440p 4K The app sees it after you open the camera again. Frames per second Auto 15 24 30 60 Switch lens by itself Zoom then changes the lens, as in your phone’s camera."],
  "the tablet was switched on last": [
    "My phone Ready My tablet Ready Quality 360p 540p 720p Frames per second Auto 15 30 Remove the camera",
    "Ready · My tablet",
    "Ready · My tablet Quality 360p 540p 720p Frames per second Auto 15 30"],
  "the tablet is in use": [
    "My phone Ready My tablet Ready. The app shows: Connecting to your tablet Quality 360p 540p 720p Frames per second Auto 15 30 Remove the camera",
    "Ready · My tablet · Connecting to your tablet",
    "Ready · My tablet This tablet zooms only into the middle 1x Quality 360p 540p 720p Frames per second Auto 15 30"],
  "switched off again": [
    "Remove the camera Windows will ask. Other cameras of this PC may stop for a moment.",
    ""],
  "removed, one file stays": [
    "The camera is gone. One unused file stays until the apps that used the camera are closed.",
    ""],
  "the chosen one is away": [
    "My phone Not at home, or switched off. Your choices below are kept. My tablet Ready Quality 360p 720p Remove the camera The tablet is not asked in its place. Choose it here if you want it.",
    "Not at home · My phone",
    "Not at home · My phone Quality 360p 720p"],
  "the chosen one is an older Tether": [
    "My phone Update Tether on the phone My tablet Ready Quality 360p 720p Remove the camera",
    "Update Tether on the phone · My phone",
    "Update Tether on the phone · My phone Quality 360p 720p"],
  "Windows forbids it": [
    "No. Not at home, or switched off Your choices below are kept. Quality 720p Remove the camera",
    ""],
  "the camera part is gone": [
    "The camera part is missing. Turn the switch off and on again. Not at home, or switched off Your choices below are kept. Quality 720p",
    ""],
};
// What is always there, left out above.
const ALWAYS = [/^Camera /, "Use a phone or tablet as a webcam PC apps can turn on its camera, at home. It must be on in Tether on " +
  "that device too.", "Which one is the camera Only this one is asked, until you choose another.",
"Higher: more heat, battery and data. An app that asks for less gets less.",
"Auto slows down in a dim room for a brighter picture.", "The camera part is installed on this PC. "];
const rest = (text) => ALWAYS.reduce((t, known) => t.replace(known, ""), text).replace(/\s+/g, " ").trim();

for (const { name, view } of ANSWERS) {
  settings("the app's own answer: " + name, { exact: view }, async (page) => {
    await go(page);
    assert.equal((await shows(page, "#cam")) ? rest(await words(page, "#cam")) : "", SHOWN[name][0]);
  });
  popup("the app's own answer: " + name, { exact: view }, async (page) => {
    await emit(page, "tray-show");
    const line = (await shows(page, "#t-cam")) ? await words(page, "#t-cam") : "";
    assert.equal(rest(line), SHOWN[name][1]);
    if (!line) return;
    await click(page, "#t-cam button");
    assert.equal(rest(await words(page, "#cam-view")), SHOWN[name][2]);
  });
}

/* ---------- Settings, Phones, Camera ---------- */

settings("nothing is asked until the page is opened, and nothing after it is left", {}, async (page) => {
  await emit(page, "camera");
  assert.equal(await count(page, "camera_state"), 0);
  await go(page);
  assert.equal(await count(page, "camera_state"), 1);
  await emit(page, "camera");
  assert.equal(await count(page, "camera_state"), 2);
  await click(page, '[data-page="audio"]');
  await emit(page, "camera");
  assert.equal(await count(page, "camera_state"), 2);
});

settings("a PC that cannot shows nothing of it", { possible: false }, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "#cam")));
});

settings("below Screen and Downloads, above Gamepad", {}, async (page) => {
  await go(page);
  const groups = ["Screen", "Downloads", "Camera", "Gamepad"];
  assert.deepEqual(await page.$$eval("#page-phones h2", (h, all) => h.filter((x) => x.offsetParent)
    .map((x) => x.textContent).filter((t) => all.includes(t)), groups), groups);
});

const OFF = { on: false, installed: false, chosen: null, devices: [], controls: null };

settings("off, as it is at first: one switch and nothing else", OFF, async (page) => {
  await go(page);
  assert.equal(await words(page, "#cam"), "Camera Use a phone or tablet as a webcam PC apps can turn on its camera, " +
    "at home. It must be on in Tether on that device too.");
  assert.equal(await page.getAttribute("#cam-on", "aria-checked"), "false");
});

settings("the first time it asks before Windows does, and Cancel changes nothing", OFF, async (page) => {
  await go(page);
  await click(page, "#cam-on");
  assert.match(await words(page, "#cam-ask"), /^Windows will ask you to allow this once Tether puts one file/);
  assert.equal(await focus(page), "cam-ask-yes");
  assert.equal(await count(page, "camera_switch"), 0);
  await click(page, "#cam-ask-no");
  assert.ok(!(await shows(page, "#cam-ask")));
  assert.equal(await focus(page), "cam-on");
  await click(page, "#cam-on");
  await click(page, "#cam-ask-yes");
  assert.deepEqual(await calls(page, "camera_switch"), [{ on: true, install: true }]);
  // While Windows asks, nothing can be pressed twice.
  assert.ok(!(await shows(page, "#cam-ask")));
  assert.equal(await page.getAttribute("#cam-on", "aria-disabled"), "true");
  assert.match(await words(page, "#cam-busy"), /^Waiting for Windows/);
  await page.click("#cam-on", { force: true });
  await answer(page);
  assert.equal(await count(page, "camera_switch"), 1);
  assert.equal(await page.getAttribute("#cam-on", "aria-checked"), "true");
  assert.equal(await page.getAttribute("#cam-on", "aria-disabled"), "false");
  assert.ok(!(await shows(page, "#cam-busy")));
});

settings("refused at Windows: it says so and stays off", { ...OFF, refuse: true }, async (page) => {
  await go(page);
  await click(page, "#cam-on");
  await click(page, "#cam-ask-yes");
  await answer(page);
  assert.equal(await words(page, "#cam-error"), "Windows did not get permission, so the camera stays off.");
  assert.equal(await page.getAttribute("#cam-on", "aria-checked"), "false");
  assert.equal(await page.getAttribute("#cam-on", "aria-disabled"), "false");
});

settings("switched off and on again with the part in place: no question", {}, async (page) => {
  await go(page);
  await click(page, "#cam-on");
  assert.ok(!(await shows(page, "#cam-which")));
  assert.equal(await words(page, "#cam-gone"), "The camera part is installed on this PC. Remove the camera");
  assert.equal(await words(page, "#cam-about-gone"), "Windows will ask. Other cameras of this PC may stop for a moment.");
  await click(page, "#cam-on");
  assert.deepEqual(await calls(page, "camera_switch"), [{ on: false, install: false }, { on: true, install: false }]);
  assert.ok(await shows(page, "#cam-which"));
});

settings("removing asks first, and says what stays", {}, async (page) => {
  await go(page);
  await click(page, "#cam-remove");
  assert.equal(await words(page, "#cam-ask"),
    "Remove the camera? Windows will ask. Other cameras of this PC may stop for a moment. Cancel Remove");
  assert.equal(await focus(page), "cam-ask-no");
  await click(page, "#cam-ask-no");
  assert.equal(await focus(page), "cam-remove");
  assert.equal(await count(page, "camera_remove"), 0);
  await click(page, "#cam-remove");
  await click(page, "#cam-ask-yes");
  assert.equal(await count(page, "camera_remove"), 1);
  assert.ok(await page.isDisabled("#cam-remove"));
  await answer(page);
  assert.ok(!(await shows(page, "#cam-gone")));
  assert.equal(await words(page, "#cam-note"), "One file goes away when you restart this PC.");
  assert.equal(await focus(page), "cam-on");
});

settings("two devices: the dot, the words, and the one that is chosen", { devices: [PHONE, is(TABLET, "off")] }, async (page) => {
  await go(page);
  assert.equal(await words(page, "#cam-which"), "Which one is the camera Only this one is asked, until you choose another.");
  assert.deepEqual(await page.$$eval("#cam-devices .fr", (r) => r.map((x) => x.innerText.replace(/\s+/g, " ").trim())),
    ["My phone Ready", "My tablet Off on the tablet"]);
  assert.deepEqual(await page.$$eval("#cam-devices .dot", (d) => d.map((x) => x.className)), ["dot ok", "dot"]);
  assert.ok(await page.isChecked("#cam-devices .fr:nth-child(1) input"));
  // The whole name can be pressed.
  await click(page, "#cam-devices .fr:nth-child(2) label");
  assert.deepEqual(await calls(page, "camera_choose"), [{ id: "a91b" }]);
  assert.ok(await page.isChecked("#cam-devices .fr:nth-child(2) input"));
});

settings("every way a device can stand", { chosen: null, controls: null, devices: [is(PHONE, "off"), is(TABLET, "old"),
  { id: "c", name: "Phone 2", tablet: false, stands: "away" }, { id: "d", name: "Phone 3", tablet: false, stands: "old" }] },
async (page) => {
  await go(page);
  assert.deepEqual(await page.$$eval("#cam-devices small", (r) => r.map((x) => x.textContent)),
    ["Off on the phone", "Update Tether on the tablet", "Not at home, or switched off", "Update Tether on the phone"]);
  assert.deepEqual(await page.$$eval("#cam-devices .dot", (d) => d.map((x) => x.className)), ["dot", "dot", "dot warn", "dot"]);
  assert.equal(await page.locator("#cam-devices input:checked").count(), 0);
  assert.ok(!(await shows(page, "#cam-lens")) && !(await shows(page, "#cam-quality")));
});

settings("in use: it says so and can be flipped", ON, async (page) => {
  await go(page);
  assert.equal(await words(page, "#cam-devices .fr:nth-child(1)"), "My phone On. An app on this PC is using its camera. Flip");
  assert.equal(await page.locator("#cam-devices button:visible").count(), 1);
  await click(page, "#cam-devices button:visible");
  assert.deepEqual(await calls(page, "camera_side"), [{ device: "5f0c", front: true }]);
  assert.equal(await choices(page, "#cam-sides"), "[Front] Back");
  await set(page, { sees: "Reconnecting..." });
  assert.match(await words(page, "#cam-devices .fr:nth-child(1)"), /^My phone On. The app shows: Reconnecting\.\.\. Flip$/);
});

settings("the chosen one is not at home", { devices: [is(PHONE, "away"), TABLET] }, async (page) => {
  await go(page);
  assert.equal(await words(page, "#cam-devices .fr:nth-child(1)"),
    "My phone Not at home, or switched off. Your choices below are kept.");
  assert.equal(await words(page, "#cam-place"), "The tablet is not asked in its place. Choose it here if you want it.");
  await pick(page, "#cam-sizes", "1080p");
  assert.deepEqual(await calls(page, "camera_quality"), [{ device: "5f0c", lines: 1080 }]);
  await set(page, { devices: [is(PHONE, "away"), is(TABLET, "off")] });
  assert.ok(!(await shows(page, "#cam-place")));
});

settings("only one paired: nothing to choose", { devices: [PHONE] }, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "#cam-which")));
  assert.equal(await words(page, "#cam-one"), "Ready My phone turns on when an app opens \u201cTether phone camera\u201d.");
  await set(page, { using: true, devices: [is(PHONE, "on")] });
  assert.equal(await words(page, "#cam-one"), "On An app on this PC is using the camera of My phone. Flip");
  await click(page, "#cam-flip");
  assert.deepEqual(await calls(page, "camera_side"), [{ device: "5f0c", front: true }]);
  await set(page, { using: false, chosen: null, devices: [is(PHONE, "off")] });
  assert.equal(await words(page, "#cam-one"), "Off on the phone Turn on PC camera in Tether on My phone, in Settings.");
});

settings("no device paired: it says what to do", { devices: [], chosen: null, controls: null }, async (page) => {
  await go(page);
  assert.equal(await words(page, "#cam-one"), "No phone or tablet is paired Pair one above, then turn on PC camera in Tether on it, in Settings.");
});

settings("side, lens and quality: only what the device has, and one click each", { few: true }, async (page) => {
  await go(page);
  assert.equal(await choices(page, "#cam-sides"), "Front [Back]");
  assert.equal(await choices(page, "#cam-lenses"), "0.6x [1x] 3x 10x");
  assert.equal(await choices(page, "#cam-sizes"), "360p 540p [720p] 1080p 1440p 4K");
  await pick(page, "#cam-lenses", "10x");
  assert.deepEqual(await calls(page, "camera_lens"), [{ device: "5f0c", lens: "4" }]);
  assert.equal(await choices(page, "#cam-sizes"), "360p 540p [720p] 1080p");
  await pick(page, "#cam-sizes", "1080p");
  assert.deepEqual(await calls(page, "camera_quality"), [{ device: "5f0c", lines: 1080 }]);
  // The chosen one again: nothing to ask the phone for.
  await pick(page, "#cam-lenses", "10x");
  assert.equal(await count(page, "camera_lens"), 1);
});

settings("one lens on a side: no buttons for it; one side: none for that", { frontOnly: true }, async (page) => {
  await go(page);
  await pick(page, "#cam-sides", "Front");
  assert.equal(await page.evaluate(() => document.activeElement.parentElement.textContent), "Front", "the keyboard stays");
  assert.ok(!(await shows(page, "#cam-lenses")) && !(await shows(page, "#cam-lens .bar")));
  await set(page, {}, { sides: ["back"], front: false });
  assert.ok(!(await shows(page, "#cam-lens")));
  assert.ok(await shows(page, "#cam-quality"));
});

settings("4K only where the app offers it", {}, async (page) => {
  await go(page);
  await set(page, {}, { qualities: [360, 540, 720, 1080, 1440] });
  assert.equal(await choices(page, "#cam-sizes"), "360p 540p [720p] 1080p 1440p");
});

settings("with the keyboard: one stop for each row, the arrows choose", {}, async (page) => {
  await go(page);
  await page.focus("#cam-lenses input:checked");
  await press(page, "ArrowRight");
  assert.deepEqual(await calls(page, "camera_lens"), [{ device: "5f0c", lens: "3" }]);
  await press(page, "Tab");
  assert.equal(await page.evaluate(() => document.activeElement.parentElement.textContent), "720p");
});

const FAST = { controls: { rates: [0, 15, 24, 30, 60], quality: 2160 } };
for (const [where, test, begin, row, sizes] of [["settings", settings, go, "#cam-rate", "#cam-sizes"],
  ["popup", popup, (page) => openView(page), "#cv-rate", "#cv-sizes"]]) {
  const [box, limit, old, update] = ["-pick", "-limit", "-old", "-update"].map((part) => row + part);

  test(where + ": pictures a second, one click each", {}, async (page) => {
    await begin(page);
    assert.equal(await choices(page, box), "Auto 15 24 [30]");
    assert.equal(await page.getAttribute(box, "aria-label"), "Frames per second");
    await pick(page, box, "24");
    await pick(page, box, "24");
    await pick(page, box, "Auto");
    assert.deepEqual(await calls(page, "camera_rate"), [{ device: "5f0c", rate: 24 }, { device: "5f0c", rate: 0 }]);
    assert.equal(await choices(page, box), "[Auto] 15 24 30");
    // Another lens, or a tablet, which has fewer.
    await set(page, {}, { rates: [0, 15, 30], rate: 15 });
    assert.equal(await choices(page, box), "Auto [15] 30");
    await page.focus(box + " input:checked");
    await press(page, "ArrowRight");
    assert.equal(await choices(page, box), "Auto 15 [30]");
  });

  test(where + ": no row without a choice, as for an older phone", { controls: { rates: [], rate: null } }, async (page) => {
    await begin(page);
    assert.ok(!(await shows(page, row)) && (await shows(page, sizes)));
    await set(page, {}, { rates: [0], rate: 0 });
    assert.ok(!(await shows(page, row)));
    await set(page, {}, { rates: [0, 30], rate: 30 });
    assert.ok(await shows(page, row));
  });

  test(where + ": 60 and the largest pictures take turns", FAST, async (page) => {
    await begin(page);
    assert.equal(await page.textContent(limit), "");
    await pick(page, box, "60");
    assert.equal(await choices(page, sizes), "360p 540p 720p [1080p] 1440p 4K");
    assert.equal(await words(page, limit), "60 works up to 1080p.");
    assert.ok(!(await shows(page, old)));
    await pick(page, sizes, "1440p");
    assert.equal(await choices(page, box), "Auto 15 24 [30] 60");
    assert.equal(await page.textContent(limit), "");
  });

  test(where + ": 60 with an older camera part asks for the new one", { ...FAST, old: true }, async (page) => {
    await begin(page);
    assert.ok(!(await shows(page, old)));
    await pick(page, box, "60");
    assert.equal(await words(page, old), "60 needs a small update of the camera part. Windows asks once. Update");
    assert.equal(await count(page, "camera_update"), 0);
    await click(page, update);
    // While Windows asks, nothing can be pressed twice.
    assert.equal(await page.getAttribute(update, "aria-disabled"), "true");
    await page.click(update, { force: true });
    await answer(page);
    assert.deepEqual(await calls(page, "camera_update"), [undefined]);
    assert.ok(!(await shows(page, old)));
    assert.equal(await choices(page, box), "Auto 15 24 30 [60]");
  });

  test(where + ": the update refused, and another rate", { ...FAST, old: true, refuse: true }, async (page) => {
    await begin(page);
    await pick(page, box, "60");
    await click(page, update);
    await answer(page);
    assert.match(await words(page, where === "popup" ? "#cv-error" : "#cam-error"), /^Windows did not get permission/);
    assert.ok(await shows(page, old), "it is still needed");
    assert.equal(await page.getAttribute(update, "aria-disabled"), "false");
    await pick(page, box, "30");
    assert.ok(!(await shows(page, old)));
  });
}

settings("a higher quality during a call: the app sees it later", ON, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "#cam-reopen")));
  await pick(page, "#cam-sizes", "1440p");
  assert.equal(await words(page, "#cam-reopen"), "The app sees it after you open the camera again.");
});

settings("what is wrong is said above, and a refused change goes back", { installed: false, problem: "The camera part is missing. Turn the switch off and on again." },
  async (page) => {
    await go(page);
    assert.equal(await words(page, "#cam-problem"), "The camera part is missing. Turn the switch off and on again.");
    assert.ok(!(await shows(page, "#cam-gone")));
    await page.evaluate(() => { window.__mock.fail.camera_quality = "My phone is not there."; });
    await pick(page, "#cam-sizes", "1080p");
    assert.equal(await words(page, "#cam-error"), "My phone is not there.");
    assert.equal(await choices(page, "#cam-sizes"), "360p 540p [720p] 1080p 1440p 4K");
    await page.evaluate(() => { window.__mock.fail = {}; });
    await pick(page, "#cam-sizes", "1080p");
    assert.ok(!(await shows(page, "#cam-error")));
  });

settings("a late answer does not undo a newer one", {}, async (page) => {
  await go(page);
  await page.evaluate(() => {
    window.__camera.late = 150;
    window.__mock.emit("camera");
  });
  await pick(page, "#cam-sizes", "1080p");
  await wait(page, 200);
  assert.equal(await choices(page, "#cam-sizes"), "360p 540p 720p [1080p] 1440p 4K");
});

settings("names are words, never markup, and go in their own direction", {
  devices: [{ ...PHONE, name: "<img src=x onerror=alert(1)>" }, { ...TABLET, name: "لوحي الجديد" }] }, async (page) => {
  await go(page);
  assert.equal(await page.locator("#cam img").count(), 0);
  assert.equal(await page.textContent("#cam-devices .fr:nth-child(1) .name"), "<img src=x onerror=alert(1)>");
  assert.equal(await page.evaluate(() => getComputedStyle(document.querySelector("#cam-devices .fr:nth-child(2) .name")).direction), "rtl");
});

/* ---------- The popup ---------- */

const openView = async (page) => {
  await emit(page, "tray-show");
  await click(page, "#t-cam button");
};
const HOME = { devices: [PHONE, TABLET] };

popup("the line: ready, and on with its zoom", HOME, async (page) => {
  await emit(page, "tray-show");
  assert.equal(await words(page, "#t-cam"), "Camera Ready \u00b7 My phone");
  await set(page, { using: true, devices: [is(PHONE, "on"), TABLET] },
    { zoom: { now: 240, least: 100, most: 800 }, part: { x: 0, y: 0, w: 417, h: 417, upright: false } });
  assert.equal(await words(page, "#t-cam"), "Camera On \u00b7 My phone \u00b7 2.4x");
  await set(page, { sees: "Reconnecting..." });
  assert.equal(await words(page, "#t-cam"), "Camera On \u00b7 My phone \u00b7 Reconnecting...");
  await set(page, { using: false, devices: [is(PHONE, "away"), TABLET] });
  assert.equal(await words(page, "#t-cam"), "Camera Not at home \u00b7 My phone");
  assert.equal(await count(page, "camera_picture"), 0);
});

for (const [name, camera] of [["the switch is off", { on: false }], ["no device is there", { devices: [is(PHONE, "away"), is(TABLET, "off")] }],
  ["this PC cannot", { possible: false }], ["the app is from before", { none: true }]]) {
  popup("no line when " + name, camera, async (page) => {
    await emit(page, "tray-show");
    assert.ok(!(await shows(page, "#t-cam")));
  });
}

popup("the popup is as tall as before without the camera, and a line taller with it", HOME, async (page) => {
  await emit(page, "tray-show");
  const [{ height }] = (await calls(page, "tray_fit")).slice(-1);
  await set(page, { on: false });
  const [{ height: less }] = (await calls(page, "tray_fit")).slice(-1);
  assert.ok(height - less > 50 && height - less < 80, height + " " + less);
});

popup("closed or behind, nothing is asked", HOME, async (page) => {
  await emit(page, "camera");
  assert.equal(await count(page, "camera_state"), 0);
});

popup("opened while no app uses it: lens and quality only, and no picture is asked for", HOME, async (page) => {
  await openView(page);
  assert.ok(!(await shows(page, "#tray")) && (await shows(page, "#cam-view")));
  assert.equal(await words(page, "#cv-state"), "Ready \u00b7 My phone");
  for (const id of ["cv-picture", "cv-zoom", "cv-auto-row"]) assert.ok(!(await shows(page, "#" + id)), id);
  assert.equal(await choices(page, "#cv-sides"), "Front [Back]");
  assert.equal(await choices(page, "#cv-lenses"), "0.6x [1x] 3x 10x");
  assert.equal(await choices(page, "#cv-sizes"), "360p 540p [720p] 1080p 1440p 4K");
  await wait(page, 150);
  assert.equal(await count(page, "camera_picture"), 0);
});

// Whether the canvas holds a picture: 255, or 0 for none.
const drawn = (page) => page.evaluate(() => {
  const c = document.createElement("canvas");
  c.width = c.height = 1;
  c.getContext("2d").drawImage(document.getElementById("cv-canvas"), 320, 180, 1, 1, 0, 0, 1, 1);
  return c.getContext("2d").getImageData(0, 0, 1, 1).data[3];
});

popup("the picture comes while an app uses the camera and the view is open, and only then", ON, async (page) => {
  await emit(page, "tray-show");
  await wait(page, 150);
  assert.equal(await count(page, "camera_picture"), 0);
  await click(page, "#t-cam button");
  await page.waitForFunction(() => window.__mock.named("camera_picture").length > 3);
  // Each names the one before, and something is drawn.
  const after = (await calls(page, "camera_picture")).map((a) => a.after);
  assert.deepEqual(after.slice(0, 3), [0, 1, 2]);
  assert.ok((await drawn(page)) === 255);
  const quiet = async (why) => {
    await wait(page, 150);
    const n = await count(page, "camera_picture");
    await wait(page, 300);
    assert.equal(await count(page, "camera_picture"), n, why);
    return n;
  };
  const more = async (n, why) => {
    await wait(page, 400);
    assert.ok((await count(page, "camera_picture")) > n, why);
  };
  // The app lets go of it.
  await set(page, { using: false, devices: [PHONE, TABLET] });
  let n = await quiet("not in use");
  assert.ok(!(await shows(page, "#cv-picture")));
  await set(page, { using: true, devices: [is(PHONE, "on"), TABLET] });
  await more(n, "in use again");
  // The window is hidden.
  await page.evaluate(() => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  n = await quiet("hidden");
  await page.evaluate(() => {
    delete document.hidden;
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await more(n, "seen again");
  await click(page, "#cv-back");
  n = await quiet("back");
  assert.equal(await drawn(page), 0, "the last picture does not stay");
  await click(page, "#t-cam button");
  await more(n, "opened again");
  await emit(page, "popup-open");
  await quiet("the popup is closed");
  assert.ok(!(await shows(page, "#cam-view")));
  await emit(page, "tray-show");
  assert.ok((await shows(page, "#tray")) && !(await shows(page, "#cam-view")), "it opens with the phone controls");
});

popup("the preview follows the video, and is never faster than the screen", ON, async (page) => {
  // Every fourth picture of a screen with 60 a second, as on one of 240 with 60.
  await page.evaluate(() => {
    const frame = window.requestAnimationFrame.bind(window);
    window.__every = 1;
    window.requestAnimationFrame = (f) => {
      const after = (n) => frame((t) => (n > 1 ? after(n - 1) : f(t)));
      return after(window.__every);
    };
  });
  const second = async () => {
    const n = await count(page, "camera_picture");
    const took = await page.evaluate(async () => {
      const begun = performance.now();
      await new Promise((r) => setTimeout(r, 1500));
      return performance.now() - begun;
    });
    return ((await count(page, "camera_picture")) - n) * 1000 / took;
  };
  await openView(page);
  await page.evaluate(async () => { window.__camera.same = await window.__camera.jpeg(); });
  const slow = await second();
  assert.ok(slow > 18 && slow < 32, "at 30 in " + slow);
  await page.evaluate(() => { window.__camera.pace = 0; });
  const fast = await second();
  assert.ok(fast > 35 && fast < 63, "as fast as it can " + fast);
  await page.evaluate(() => { window.__every = 4; });
  const held = await second();
  assert.ok(held > 8 && held < 17, "a screen with 15 a second " + held);
});

popup("no new picture, or one that cannot be read: it does not ask without a pause", ON, async (page) => {
  await page.evaluate(() => { window.__camera.broken = true; });
  await openView(page);
  await wait(page, 700);
  assert.ok((await count(page, "camera_picture")) <= 3, "broken");
  // The app has let go and the page does not know it yet.
  await page.evaluate(() => { window.__camera.broken = false; window.__camera.view.using = false; });
  await wait(page, 600);
  const n = await count(page, "camera_picture");
  await wait(page, 1000);
  assert.ok((await count(page, "camera_picture")) - n <= 3, "nothing");
});

const rate = (page) => words(page, "#cv-coming");

popup("how many pictures a second come is above left, and once a second anew", { ...ON, fps: 60 }, async (page) => {
  await openView(page);
  await page.waitForSelector("#cv-coming:not([hidden])");
  assert.equal(await rate(page), "720p 60 fps");
  // Many answers a second with another number each, and the text is written once in that time.
  await page.evaluate(() => {
    window.__writes = 0;
    new MutationObserver(() => { window.__writes += 1; }).observe(document.getElementById("cv-fps"), { childList: true, characterData: true, subtree: true });
    setInterval(() => { window.__camera.fps += 1; }, 20); // Another one each time it is looked at.
  });
  const n = await count(page, "camera_picture");
  await wait(page, 2500);
  assert.ok((await count(page, "camera_picture")) - n > 40, "it follows the video");
  const writes = await page.evaluate(() => window.__writes);
  assert.ok(writes >= 1 && writes <= 3, "written " + writes + " times");
});

const twice = (page) => page.evaluate(() => {
  const ids = [...document.querySelectorAll("[id]")].map((n) => n.id);
  return ids.filter((id, i) => ids.indexOf(id) !== i);
});
settings("no id is there twice", {}, async (page) => {
  await go(page);
  assert.deepEqual(await twice(page), []);
});
popup("no id is there twice", ON, async (page) => {
  await openView(page);
  assert.deepEqual(await twice(page), []);
});

popup("the rate goes on being right when no new picture comes, and no question is asked for it", { ...ON, lines: 2160 }, async (page) => {
  await openView(page);
  await page.waitForSelector("#cv-coming:not([hidden])");
  assert.equal(await rate(page), "4K 30 fps");
  await page.evaluate(() => { Object.assign(window.__camera, { still: true, fps: 0 }); });
  const n = await count(page, "camera_picture");
  await page.waitForFunction(() => document.getElementById("cv-fps").textContent === "0 fps", null, { timeout: 2500 });
  assert.ok((await count(page, "camera_picture")) - n <= 3);
});

popup("the rate is there only while the video is", { ...ON, fps: null, lines: 0 }, async (page) => {
  const there = () => shows(page, "#cv-coming");
  const comes = () => page.waitForSelector("#cv-coming:not([hidden])", { timeout: 1500 });
  await openView(page);
  await wait(page, 200);
  assert.ok(!(await there()), "it starts");
  await page.evaluate(() => { window.__camera.fps = 15; });
  await comes();
  assert.equal(await rate(page), "15 fps", "the size is not known");
  for (const sees of ["Reconnecting...", "The phone's camera is in use"]) {
    await set(page, { sees });
    assert.ok(!(await there()), sees);
    await wait(page, 150);
    assert.ok(!(await there()), sees);
    await set(page, { sees: null });
    await comes();
  }
  // The app's answer knows it before the page has heard.
  await page.evaluate(() => { window.__camera.fps = null; });
  await wait(page, 150);
  assert.ok(!(await there()), "not live any more");
  await page.evaluate(() => { window.__camera.fps = 30; });
  await comes();
  await set(page, { using: false, devices: [PHONE, TABLET] });
  assert.ok(!(await there()), "no app uses it");
  assert.equal(await page.textContent("#cv-coming-hint"), "");
  await set(page, { using: true, devices: [is(PHONE, "on"), TABLET] });
  await comes();
  await click(page, "#cv-back");
  await click(page, "#t-cam button");
  await comes();
});

popup("the rate is in the way of nothing and is not said by itself", { ...ZOOMED, fps: 120, lines: 1080 }, async (page) => {
  await openView(page);
  await page.waitForSelector("#cv-coming:not([hidden])");
  let mine;
  for (const large of [2, 1.5, 1]) {
    await page.evaluate((z) => { document.documentElement.style.zoom = z; }, large);
    await settle(page);
    const boxes = await page.evaluate(() => ["cv-coming", "cv-picture", "cv-middle", "cv-map", "cv-words"].map((id) => {
      const { left, top, right, bottom } = document.getElementById(id).getBoundingClientRect();
      return { id, left, top, right, bottom };
    }));
    const [, all, ...others] = boxes;
    [mine] = boxes;
    assert.ok(mine.left > all.left && mine.top > all.top && mine.right < all.right && mine.bottom < all.bottom, "outside");
    for (const o of others) {
      // With the largest text the words lie over everything until they fade.
      if (o.right === o.left || (large === 2 && o.id === "cv-words")) continue;
      const beside = mine.right <= o.left || o.right <= mine.left || mine.bottom <= o.top || o.bottom <= mine.top;
      assert.ok(beside, o.id + " at " + large);
    }
  }
  // A drag that begins on it moves the picture.
  const [x, y] = [(mine.left + mine.right) / 2, (mine.top + mine.bottom) / 2];
  assert.equal(await page.evaluate(([a, b]) => document.elementFromPoint(a, b).closest("#cv-coming"), [x, y]), null);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 40, y + 10, { steps: 3 });
  await page.mouse.up();
  await settle(page);
  assert.ok((await count(page, "camera_move")) >= 1);
  // It stays when the words go.
  await wait(page, 4600);
  assert.equal(await page.evaluate(() => getComputedStyle(document.getElementById("cv-coming")).opacity), "1");
  const said = await page.evaluate(() => {
    const box = document.getElementById("cv-picture");
    const live = [...box.querySelectorAll("#cv-coming, #cv-coming-hint")].some((n) => n.closest("[aria-live], [role=status], [role=alert]"));
    return { live, hidden: document.getElementById("cv-coming").getAttribute("aria-hidden"),
      about: box.getAttribute("aria-describedby").split(" ").map((id) => document.getElementById(id).textContent).join(" ") };
  });
  assert.ok(!said.live && said.hidden === "true");
  assert.ok(said.about.endsWith("1080p, 120 pictures a second."), said.about);
});

popup("zoom and moving do not wait behind the pictures", ZOOMED, async (page) => {
  await openView(page);
  await page.evaluate(() => { window.__camera.pace = 0; });
  await wait(page, 200);
  // A question about a picture that hangs for a second is none of theirs.
  await page.evaluate(() => { window.__camera.still = true; });
  await wait(page, 100);
  const took = await page.evaluate(async () => {
    const begun = performance.now();
    document.getElementById("cv-in").click();
    while (!window.__mock.named("camera_zoom").length) await new Promise((r) => setTimeout(r, 1));
    return performance.now() - begun;
  });
  assert.ok(took < 100, took + " ms");
});

popup("plus, minus and the slider show the total and stop at the ends", ON, async (page) => {
  await openView(page);
  assert.equal(await words(page, "#cv-total"), "1x");
  assert.equal(await page.inputValue("#cv-slider"), "0");
  assert.equal(await page.getAttribute("#cv-out", "aria-disabled"), "true");
  await page.click("#cv-out", { force: true });
  await settle(page);
  assert.equal(await count(page, "camera_zoom"), 0);
  await click(page, "#cv-in");
  assert.deepEqual(await calls(page, "camera_zoom"), [{ device: "5f0c", total: 120 }]);
  assert.equal(await words(page, "#cv-total"), "1.2x");
  for (let i = 0; i < 14; i++) await page.click("#cv-in", { force: true });
  await wait(page, 100);
  assert.equal(await words(page, "#cv-total"), "8x");
  assert.equal(await page.inputValue("#cv-slider"), "1000");
  assert.equal(await page.getAttribute("#cv-in", "aria-disabled"), "true");
  // Half way on the slider is as much again from either end.
  await page.evaluate(() => {
    const s = document.getElementById("cv-slider");
    s.value = 500;
    s.dispatchEvent(new Event("input", { bubbles: true }));
    s.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await wait(page, 100);
  assert.equal((await calls(page, "camera_zoom")).at(-1).total, 283);
  assert.equal(await page.getAttribute("#cv-slider", "aria-valuetext"), "2.8x");
  // The slider's own arrows make the same steps as plus and minus.
  await page.focus("#cv-slider");
  await press(page, "ArrowRight");
  await wait(page, 60);
  assert.equal((await calls(page, "camera_zoom")).at(-1).total, 340);
  await press(page, "Home");
  await wait(page, 60);
  assert.equal(await words(page, "#cv-total"), "1x");
});

// The picture's box, and a drag over it in parts of its size.
const box = (page) => page.locator("#cv-picture").boundingBox();

popup("dragging: all of the way since the pointer went down, the picture goes with it", ZOOMED, async (page) => {
  await openView(page);
  const b = await box(page);
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width * 0.75, b.y + b.height * 0.4);
  await wait(page, 80);
  await page.mouse.move(b.x + b.width * 0.6, b.y + b.height * 0.4);
  await page.mouse.up();
  await wait(page, 80);
  const moves = await calls(page, "camera_move");
  const near = (a, [right, down, begin]) => {
    assert.ok(Math.abs(a.right - right) < 0.005 && Math.abs(a.down - down) < 0.005, JSON.stringify(a));
    assert.equal(a.begin, begin);
  };
  assert.equal(moves.length, 2);
  near(moves[0], [0.25, -0.1, true]);
  near(moves[1], [0.1, -0.1, false]);
  // To the right with the pointer: what is seen lies further left.
  assert.ok((await page.evaluate(() => window.__camera.view.controls.part.x)) < 386);
  // The pointer over it without the button does nothing, nor does a click.
  await page.mouse.move(b.x + 40, b.y + 40);
  await page.mouse.click(b.x + 40, b.y + 60);
  await settle(page);
  assert.equal(await count(page, "camera_move"), 2);
});

popup("dragging fast: one at a time, at most 20 a second, and the last one always", ZOOMED, async (page) => {
  await page.evaluate(() => { window.__camera.takes = 5; });
  await openView(page);
  const b = await box(page);
  await page.mouse.move(b.x + 20, b.y + 90);
  await page.mouse.down();
  for (let i = 1; i <= 120; i++) {
    await page.mouse.move(b.x + 20 + i * 2, b.y + 90);
    if (i % 4 === 0) await wait(page, 5);
  }
  await page.mouse.up();
  await wait(page, 150);
  const sent = await page.evaluate(() => window.__mock.named("camera_move").map((c) => ({ ...c.args, at: c.at })));
  assert.ok(sent.length > 3, String(sent.length));
  for (let i = 1; i < sent.length; i++) assert.ok(sent[i].at - sent[i - 1].at >= 49, "too soon: " + (sent[i].at - sent[i - 1].at));
  assert.ok(Math.abs(sent.at(-1).right - 240 / b.width) < 0.005, JSON.stringify(sent.at(-1)));
  assert.deepEqual(sent.map((s) => s.begin), sent.map((_, i) => i === 0));
  assert.equal(await page.evaluate(() => window.__camera.most), 1);
});

popup("a slow answer: the next waits for it, and a new drag does not swallow the end of the last", ZOOMED, async (page) => {
  await page.evaluate(() => { window.__camera.takes = 300; });
  await openView(page);
  const b = await box(page);
  const drag = async (way) => {
    await page.mouse.move(b.x + 100, b.y + 90);
    await page.mouse.down();
    await page.mouse.move(b.x + 100 + way / 2, b.y + 90);
    await page.mouse.move(b.x + 100 + way, b.y + 90);
    await page.mouse.up();
  };
  await drag(60);
  await drag(-40);
  await wait(page, 1300);
  const moves = await calls(page, "camera_move");
  assert.deepEqual(moves.map((m) => [Math.round(m.right * b.width), m.begin]), [[30, true], [60, false], [-40, true]]);
  assert.equal(await page.evaluate(() => window.__camera.most), 1);
});

popup("the slider: one at a time too, its thumb stays with the pointer, and the last one is sent", ON, async (page) => {
  await page.evaluate(() => { window.__camera.takes = 120; });
  await openView(page);
  const s = await page.locator("#cv-slider").boundingBox();
  await page.mouse.move(s.x + 8, s.y + s.height / 2);
  await page.mouse.down();
  for (let i = 1; i <= 30; i++) {
    await page.mouse.move(s.x + 8 + i * 3, s.y + s.height / 2);
    await wait(page, 8);
  }
  const held = await page.inputValue("#cv-slider");
  await wait(page, 300);
  assert.equal(await page.inputValue("#cv-slider"), held);
  await page.mouse.up();
  await wait(page, 300);
  const sent = await calls(page, "camera_zoom");
  assert.ok(sent.length < 10, String(sent.length));
  assert.equal(sent.at(-1).total, Math.round(100 * 8 ** (Number(held) / 1000)));
  assert.equal(await page.inputValue("#cv-slider"), held);
  assert.equal(await page.evaluate(() => window.__camera.most), 1);
});

popup("the keys on the picture: right shows what is further right, plus and minus zoom", ZOOMED, async (page) => {
  await openView(page);
  await press(page, "Tab", "Tab", "Tab");
  assert.equal(await focus(page), "cv-picture");
  const x = () => page.evaluate(() => window.__camera.view.controls.part.x);
  const was = await x();
  await press(page, "ArrowRight");
  await wait(page, 60);
  assert.deepEqual(await calls(page, "camera_move"), [{ device: "5f0c", right: -0.1, down: 0, begin: true }]);
  assert.ok((await x()) > was);
  await press(page, "ArrowUp");
  await wait(page, 60);
  assert.deepEqual((await calls(page, "camera_move"))[1], { device: "5f0c", right: 0, down: 0.1, begin: true });
  await press(page, "+");
  await wait(page, 60);
  await press(page, "-");
  await wait(page, 60);
  await press(page, "=");
  await wait(page, 60);
  assert.deepEqual((await calls(page, "camera_zoom")).map((z) => z.total), [290, 240, 290]);
  // Held down: what waits is one way, nothing is lost.
  await page.evaluate(() => { window.__camera.takes = 200; });
  await press(page, "ArrowLeft", "ArrowLeft", "ArrowLeft", "ArrowDown");
  await wait(page, 500);
  const held = (await calls(page, "camera_move")).slice(2);
  assert.ok(held.length === 2, JSON.stringify(held));
  assert.ok(Math.abs(held[0].right + held[1].right - 0.3) < 1e-9 && Math.abs(held[1].down + 0.1) < 1e-9);
  assert.ok(held.every((h) => h.begin));
});

popup("the words on the picture, and what can be moved", ON, async (page) => {
  await openView(page);
  assert.equal(await words(page, "#cv-words"), "Zoom in to move it");
  assert.ok(!(await shows(page, "#cv-middle")) && !(await shows(page, "#cv-map")));
  const b = await box(page);
  const drag = async () => {
    await page.mouse.move(b.x + 100, b.y + 90);
    await page.mouse.down();
    await page.mouse.move(b.x + 150, b.y + 90);
    await page.mouse.up();
    await settle(page);
  };
  await drag();
  await page.focus("#cv-picture");
  await press(page, "ArrowRight");
  assert.equal(await count(page, "camera_move"), 0, "all of it is seen");
  await page.mouse.move(1, 1);
  await page.evaluate(() => document.activeElement.blur());
  await set(page, {}, { zoom: { now: 240, least: 100, most: 800 }, part: { x: 386, y: 214, w: 417, h: 417, upright: false } });
  assert.equal(await words(page, "#cv-words"), "Drag to move");
  assert.ok((await shows(page, "#cv-middle")) && (await shows(page, "#cv-map")));
  await page.focus("#cv-middle");
  await press(page, "Enter");
  assert.deepEqual(await calls(page, "camera_middle"), [{ device: "5f0c" }]);
  assert.ok(!(await shows(page, "#cv-middle")), "it is in the middle");
  assert.equal(await focus(page), "cv-picture", "the keyboard stays near");
  await page.evaluate(() => document.activeElement.blur());
  await set(page, {}, { auto: true, moves: false });
  assert.equal(await words(page, "#cv-words"), "Always the middle");
  assert.ok(!(await shows(page, "#cv-map")));
  await drag();
  assert.equal(await count(page, "camera_move"), 0);
});

popup("a device that cannot move it says so, and has no switch", FIXED, async (page) => {
  await openView(page);
  assert.equal(await words(page, "#cv-words"), "This tablet zooms only into the middle");
  assert.ok(!(await shows(page, "#cv-auto-row")) && !(await shows(page, "#cv-lenses")));
  await set(page, { devices: [is(PHONE, "on"), TABLET], chosen: PHONE.id });
  assert.equal(await words(page, "#cv-words"), "This phone zooms only into the middle");
  await set(page, {}, { zoom: { now: 100, least: 100, most: 100 } });
  assert.ok(!(await shows(page, "#cv-zoom")) && !(await shows(page, "#cv-words")), "it cannot zoom at all");
});

popup("by keyboard the keys are named instead", ZOOMED, async (page) => {
  await openView(page);
  await press(page, "Tab", "Tab", "Tab");
  assert.match(await words(page, "#cv-words"), /move .* zoom$/);
  assert.match(await page.evaluate(() => document.getElementById("cv-hint").textContent), /arrow keys/);
  await press(page, "Tab");
  assert.equal(await words(page, "#cv-words"), "Drag to move");
});

popup("the words fade after a moment and come back with the pointer", ON, async (page) => {
  await openView(page);
  const seen = () => page.evaluate(() => Number(getComputedStyle(document.getElementById("cv-words")).opacity));
  await page.mouse.move(1, 1);
  assert.equal(await seen(), 1);
  await wait(page, 4600);
  assert.equal(await seen(), 0);
  const b = await box(page);
  await page.mouse.move(b.x + 60, b.y + 60);
  await wait(page, 400);
  assert.equal(await seen(), 1);
  // Nothing to move: pressing plus brings other words.
  await page.mouse.move(1, 1);
  await wait(page, 4600);
  assert.equal(await seen(), 0);
  await click(page, "#cv-in");
  await wait(page, 400);
  assert.equal(await words(page, "#cv-words"), "Drag to move");
  assert.equal(await seen(), 1);
});

popup("switch lens by itself: moving is off, and a lens leads to its zoom while it stays on", ZOOMED, async (page) => {
  await openView(page);
  assert.equal(await words(page, "#cv-auto-row"), "Switch lens by itself Zoom then changes the lens, as in your phone\u2019s camera.");
  await click(page, "#cv-auto");
  assert.deepEqual(await calls(page, "camera_auto"), [{ device: "5f0c", on: true }]);
  assert.equal(await words(page, "#cv-auto-row"), "Switch lens by itself Moving is off: a new lens would make the picture jump.");
  assert.equal(await words(page, "#cv-words"), "Always the middle");
  await pick(page, "#cv-lenses", "3x");
  assert.deepEqual(await calls(page, "camera_lens"), [{ device: "5f0c", lens: "3" }]);
  assert.equal(await words(page, "#cv-total"), "3x");
  assert.equal(await page.getAttribute("#cv-auto", "aria-checked"), "true");
  await click(page, "#cv-in");
  await wait(page, 60);
  assert.equal(await words(page, "#cv-total"), "3.6x");
  // The same lens again: back to its own zoom.
  await pick(page, "#cv-lenses", "3x");
  assert.equal(await count(page, "camera_lens"), 2);
  assert.equal(await words(page, "#cv-total"), "3x");
  await set(page, { using: false }, { zoom: null, part: null });
  assert.ok(!(await shows(page, "#cv-auto-row")), "only while an app uses the camera");
});

popup("for a tablet it is the tablet's camera", { ...ON, chosen: TABLET.id, devices: [PHONE, is(TABLET, "on")] }, async (page) => {
  await openView(page);
  assert.match(await words(page, "#cv-auto-row"), /as in your tablet\u2019s camera\.$/);
});

popup("another device, chosen at the head", ON, async (page) => {
  await openView(page);
  assert.equal(await words(page, "#cv-state"), "On \u00b7 My phone");
  await click(page, "#cv-pick");
  assert.equal(await page.getAttribute("#cv-pick", "aria-expanded"), "true");
  assert.deepEqual(await page.$$eval("#cv-devices button", (b) => b.map((x) => x.innerText.replace(/\s+/g, " "))),
    ["My phone On", "My tablet Ready"]);
  assert.equal(await page.evaluate(() => document.activeElement.textContent), "My phoneOn");
  await press(page, "Escape");
  assert.ok(!(await shows(page, "#cv-devices")) && (await shows(page, "#cam-view")));
  assert.equal(await focus(page), "cv-pick");
  await click(page, "#cv-pick");
  await click(page, "#cv-devices button:nth-child(2)");
  assert.deepEqual(await calls(page, "camera_choose"), [{ id: "a91b" }]);
  assert.ok(!(await shows(page, "#cv-devices")));
  await set(page, { devices: [is(PHONE, "on")], chosen: PHONE.id });
  assert.ok(!(await shows(page, "#cv-pick")), "one: nothing to choose");
});

popup("Escape goes back first, then closes", ON, async (page) => {
  await emit(page, "tray-show");
  const fits = async () => (await calls(page, "tray_fit")).map((f) => f.height);
  const [before] = (await fits()).slice(-1);
  await click(page, "#t-cam button");
  assert.equal(await focus(page), "cam-view");
  const [inside] = (await fits()).slice(-1);
  assert.ok(Math.abs(inside - before) < 70, before + " " + inside);
  const asked = await count(page, "tray_state");
  await press(page, "Escape");
  assert.ok((await shows(page, "#tray")) && !(await shows(page, "#cam-view")));
  assert.equal(await count(page, "popup_hide"), 0);
  assert.equal((await fits()).at(-1), before);
  assert.equal(await count(page, "tray_state"), asked + 1, "what is there may be old");
  assert.equal(await page.evaluate(() => document.activeElement.closest("#t-cam") !== null), true);
  await press(page, "Escape");
  assert.equal(await count(page, "popup_hide"), 1);
});

popup("the phone controls ask for nothing while the camera is in front", ON, async (page) => {
  await openView(page);
  const n = await count(page, "tray_state");
  await emit(page, "tray-changed");
  assert.equal(await count(page, "tray_state"), n);
});

popup("switched off elsewhere while it is open: back to the phone controls", ON, async (page) => {
  await openView(page);
  await set(page, { on: false });
  assert.ok((await shows(page, "#tray")) && !(await shows(page, "#cam-view")) && !(await shows(page, "#t-cam")));
});

popup("the chosen one leaves while it is open: it says so and stays", ON, async (page) => {
  await openView(page);
  await set(page, { using: false, devices: [is(PHONE, "away"), is(TABLET, "off")] }, { zoom: null, part: null });
  assert.equal(await words(page, "#cv-state"), "Not at home \u00b7 My phone");
  await set(page, { controls: null });
  assert.equal(await words(page, "#cv-empty"), "My phone has not said yet what its camera can do.");
});

popup("a higher quality, a fault and a refused change are said in the view", ON, async (page) => {
  await openView(page);
  await pick(page, "#cv-sizes", "1080p");
  assert.equal(await words(page, "#cv-reopen"), "The app sees it after you open the camera again.");
  const PRIVACY = "Windows does not let apps use the camera. Check Settings > Privacy > Camera.";
  await set(page, { problem: PRIVACY });
  assert.equal(await words(page, "#cv-problem"), PRIVACY);
  assert.equal(await words(page, "#cv-state"), "Not working \u00b7 My phone");
  await page.evaluate(() => { window.__mock.fail.camera_lens = "My phone did not answer."; });
  await pick(page, "#cv-lenses", "3x");
  assert.equal(await words(page, "#cv-error"), "My phone did not answer.");
  assert.equal(await choices(page, "#cv-lenses"), "0.6x [1x] 3x 10x");
  await page.evaluate(() => { window.__mock.fail = { camera_zoom: "My phone did not answer." }; });
  await click(page, "#cv-in");
  await wait(page, 60);
  assert.equal(await words(page, "#cv-total"), "1x", "it goes back to what it is");
  await click(page, "#cv-back");
  assert.equal(await words(page, "#t-cam"), "Camera Not working \u00b7 My phone");
});

popup("a screen reader hears what the picture is and what it shows instead", { ...ZOOMED, sees: "Reconnecting..." }, async (page) => {
  await openView(page);
  assert.equal(await page.getAttribute("#cv-picture", "aria-label"), "What the app on this PC gets: Reconnecting...");
  const unnamed = await page.$$eval("#cam-view button, #cam-view input", (all) =>
    all.filter((e) => e.offsetParent && !(e.getAttribute("aria-label") || e.getAttribute("aria-labelledby") || e.closest("label") || e.textContent.trim())).length);
  assert.equal(unnamed, 0);
});

// Everything stays inside the window, whatever the names and the size of the text.
for (const zoom of [1, 1.5, 2]) {
  popup("long and right-to-left names fit, text at " + zoom * 100 + " %",
    { ...ZOOMED, devices: [is({ ...PHONE, name: "هاتفي الجديد جدًا في المكتب" }, "on"), { ...TABLET, name: "Workshop computer upstairs tablet two" }] },
    async (page) => {
      await page.evaluate((z) => { document.documentElement.style.zoom = z; }, zoom);
      await emit(page, "tray-show");
      const wide = (sel) => page.$eval(sel, (s) => [...s.querySelectorAll("button,label,p,small,h1,canvas")]
        .filter((e) => e.offsetParent && e.getBoundingClientRect().right > s.getBoundingClientRect().right + 1).map((e) => e.id || e.textContent));
      assert.deepEqual(await wide("#t-cam"), []);
      await click(page, "#t-cam button");
      assert.deepEqual(await wide("#cam-view"), []);
      await click(page, "#cv-pick");
      assert.deepEqual(await wide("#cam-view"), []);
    });
}

/* ---------- Pictures ---------- */

const SCHEMES = (process.env.SCHEMES || "dark,black,light").split(",");
const SYNC = { sync: { paired: true, connected: true }, sound: { playing: false }, battery: 82,
  devices: [{ id: "p1", name: "My phone", connected: true }, { id: "t1", name: "My tablet", connected: true }] };
const LONG = "Workshop computer upstairs tablet two";
const RTL = "هاتفي الجديد في المكتب";

const ask = (page) => click(page, "#cam-on");
const SETTINGS = {
  "off": [OFF],
  "first-time": [OFF, ask],
  "waiting-for-windows": [OFF, async (page) => { await ask(page); await click(page, "#cam-ask-yes"); }],
  "refused": [{ ...OFF, refuse: true }, async (page) => { await ask(page); await click(page, "#cam-ask-yes"); await answer(page); }],
  "two": [{ devices: [PHONE, is(TABLET, "off")] }],
  "phone-chosen": [{}],
  "fewer-sizes": [{ controls: { lens: "4", qualities: [360, 540, 720, 1080] } }],
  "in-use": [{ ...ON, controls: { lens: "3", quality: 1080 } }],
  "in-use-words": [{ ...ON, sees: "Reconnecting...", reopen: true, controls: { quality: 1440 } }],
  "tablet-one-lens": [{ chosen: TABLET.id, controls: { lenses: [{ id: "0", zoom: 100 }], auto: null, qualities: [360, 540, 720, 1080] } }],
  "away": [{ devices: [is(PHONE, "away"), TABLET] }],
  "fps": [{ controls: { rate: 24 } }],
  "fps-tablet": [{ chosen: TABLET.id, controls: { ...FIXED.controls, zoom: null, part: null, rates: [0, 15, 30] } }],
  "fps-60": [FAST, (page) => pick(page, "#cam-rate-pick", "60")],
  "fps-update": [{ ...FAST, old: true }, (page) => pick(page, "#cam-rate-pick", "60")],
  "one": [{ devices: [PHONE] }],
  "one-in-use": [{ ...ON, devices: [is(PHONE, "on")] }],
  "one-off": [{ devices: [is(PHONE, "off")], chosen: null, controls: null }],
  "none-paired": [{ devices: [], chosen: null, controls: null }],
  "off-later": [{ on: false }],
  "remove": [{}, (page) => click(page, "#cam-remove")],
  "problem": [{ problem: "Windows does not let apps use the camera. Check Settings > Privacy > Camera." }],
  "names": [{ devices: [{ ...PHONE, name: RTL }, { ...TABLET, name: LONG + " " + LONG }] }],
};
const POPUP = {
  "line-ready": [HOME, null, true],
  "line-on": [ON, null, true],
  "line-away": [{ devices: [is(PHONE, "away"), TABLET] }, null, true],
  "ready": [HOME],
  "at-1x": [ON],
  "moved": [ZOOMED],
  "keyboard": [ZOOMED, (page) => press(page, "Tab", "Tab", "Tab")],
  "auto": [AUTO],
  "cannot-move": [FIXED],
  "faded": [ZOOMED, (page) => wait(page, 4600)],
  "white-picture": [{ ...ZOOMED, white: true }],
  "upright": [{ ...ZOOMED, controls: { ...ZOOMED.controls, part: { x: 300, y: 420, w: 417, h: 132, upright: true } } }],
  "devices": [ON, (page) => click(page, "#cv-pick")],
  "reopen": [ON, (page) => pick(page, "#cv-sizes", "1440p")],
  "fps": [{ ...ON, controls: { rate: 24 } }],
  "fps-tablet": [{ ...FIXED, controls: { ...FIXED.controls, rates: [0, 15, 30] } }],
  "fps-60": [{ ...ON, ...FAST }, (page) => pick(page, "#cv-rate-pick", "60")],
  "fps-update": [{ ...ON, ...FAST, old: true }, (page) => pick(page, "#cv-rate-pick", "60")],
  "problem": [{ ...HOME, problem: "Windows does not let apps use the camera. Check Settings > Privacy > Camera." }],
  "nothing-said": [{ ...HOME, controls: null }],
  "names": [{ ...ZOOMED, devices: [is({ ...PHONE, name: RTL }, "on"), { ...TABLET, name: LONG }] }, (page) => click(page, "#cv-pick")],
  "long-name": [{ ...ZOOMED, devices: [is({ ...PHONE, name: LONG + " " + LONG }, "on"), TABLET] }],
};

async function shoot(browser) {
  let failed = 0;
  const shot = async (page, scheme, name) => {
    fs.mkdirSync(path.join(OUT, scheme), { recursive: true });
    await page.screenshot({ path: path.join(OUT, scheme, name + ".png") });
    if (page.problems.length) {
      failed += 1;
      console.log(name + ": " + page.problems.join("\n"));
    }
    await page.context().close();
  };
  for (const scheme of SCHEMES) {
    for (const [name, [camera, act]] of Object.entries(SETTINGS)) {
      for (const [end, viewport, zoom] of [["", { width: 780, height: 600 }, 1], ["-narrow", { width: 680, height: 600 }, 1],
        ["-large-text", { width: 1040, height: 800 }, 1.5]]) {
        if (!("settings-" + name + end).includes(ONLY)) continue;
        if (end && !["in-use", "first-time", "names", "remove", "fps", "fps-update"].includes(name)) continue;
        // Tall enough for the row at the end.
        const size = name.startsWith("fps") ? { ...viewport, height: 1000 } : viewport;
        const page = await open(browser, "index.html", { config: { camera }, scheme, viewport: size, scale: 1.5 });
        await page.evaluate((z) => { document.documentElement.style.zoom = z; }, zoom);
        await go(page);
        if (act) await act(page);
        await page.evaluate(() => {
          const main = document.querySelector(".main");
          main.scrollTop += document.getElementById("cam").getBoundingClientRect().top - main.getBoundingClientRect().top;
        });
        if (name.startsWith("fps") && zoom > 1) await page.evaluate(() => document.getElementById("cam-rate").scrollIntoView({ block: "end" }));
        await page.mouse.move(1, 1);
        await shot(page, scheme, "settings-" + name + end);
      }
    }
    for (const [name, [camera, act, line]] of Object.entries(POPUP)) {
      for (const [end, zoom] of [["", 1], ["-large-text", 1.5], ["-text-200", 2]]) {
        if (!("popup-" + name + end).includes(ONLY)) continue;
        if (end && !["line-on", "moved", "keyboard", "names", "fps", "fps-update"].includes(name)) continue;
        const page = await open(browser, "popup.html", { config: { ...SYNC, camera }, scheme, scale: 2, viewport: { width: 340, height: 656 } });
        await page.evaluate((z) => { document.documentElement.style.zoom = z; }, zoom);
        if (line) await emit(page, "tray-show");
        else await openView(page);
        if (camera.using && !line) await page.waitForFunction(() => window.__mock.named("camera_picture").length > 1);
        if (act) await act(page);
        await page.mouse.move(1, 1);
        // As tall as the app would make it, on a 1080p screen at 150 %.
        const { height } = (await calls(page, "tray_fit")).at(-1);
        await page.setViewportSize({ width: 340, height: Math.min(656, Math.ceil(height)) });
        await wait(page, 250);
        if (name.startsWith("fps") && zoom > 1) await page.evaluate(() => document.getElementById("cv-rate").scrollIntoView({ block: "end" }));
        await shot(page, scheme, "popup-" + name + end);
      }
    }
  }
  return failed;
}

// The names of what goes with each command, as the app's own code has them: a wrong one fails only there.
const RUST = fs.readFileSync(path.join(__dirname, "..", "src", "camera.rs"), "utf8");
const TAKES = Object.fromEntries([...RUST.matchAll(/^pub fn (camera_\w+)\(app: AppHandle(?:, )?(.*?)\) ->/gm)]
  .map(([, name, args]) => [name, args.split(", ").filter(Boolean).map((a) => a.split(":")[0]).sort().join()]));
const asked = new Set();

(async () => {
  const browser = await launch();
  let failed = 0;
  for (const t of process.env.SHOTS ? [] : tests.filter((x) => x.name.includes(ONLY))) {
    const config = t.file === "popup.html" ? { ...SYNC, devices: null, camera: t.camera } : { camera: t.camera };
    const page = await open(browser, t.file, { config, viewport: t.file === "popup.html" ? { width: 340, height: 600 } : undefined });
    try {
      await t.run(page);
      const all = await page.evaluate(() => window.__mock.calls.filter((c) => c.cmd.startsWith("camera_")));
      for (const { cmd, args } of all) {
        asked.add(cmd);
        assert.equal(Object.keys(args || {}).sort().join(), TAKES[cmd], cmd);
      }
      assert.deepEqual(page.problems, []);
      console.log("ok    " + t.name);
    } catch (e) {
      failed += 1;
      console.log("FAIL  " + t.name + "\n" + e.stack);
    }
    await page.context().close();
  }
  if (!ONLY && !process.env.SHOTS) assert.deepEqual([...asked].sort(), Object.keys(TAKES).sort());
  if (process.argv[2] !== "-") {
    failed += await shoot(browser);
    console.log("pictures in " + OUT);
  }
  await browser.close();
  console.log(failed ? failed + " failed" : "all " + tests.length + " passed");
  process.exit(failed ? 1 : 0);
})();
