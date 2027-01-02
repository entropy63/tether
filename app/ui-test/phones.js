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
    assert.deepEqual(await calls(page, "phones_remove"), [{ id: "ab".repeat(32), withAdded: false }]);
    assert.ok(await shows(page, "ph-none"));
    assert.ok(await shows(page, "ph-rule"));
    await click(page, "#ph-remove-rule");
    assert.ok(!(await shows(page, "ph-rule")));
  });

test("eight devices: no code, and it says why",
  { rule: true, phones: Array.from({ length: 8 }, (_, i) => ({ id: String(i).repeat(64), name: "Device " + i })) },
  async (page) => {
    await go(page);
    assert.ok(await page.isDisabled("#ph-show"));
    assert.equal(await page.textContent("#ph-full"), "This PC can keep 8 devices. Remove one first.");
    await page.evaluate(() => window.__phones.leaves(0));
    await settle(page);
    assert.ok(await page.isEnabled("#ph-show"));
    assert.ok(!(await shows(page, "ph-full")));
  });

const PAIR = { rule: true, phones: [
  { id: "a".repeat(64), name: "Phone", battery: 80 }, { id: "b".repeat(64), name: "Tablet", connected: false }] };

test("one device: the page is as it was", { rule: true, phones: [{ name: "Phone", battery: 80 }] }, async (page) => {
  await go(page);
  assert.equal(await page.textContent("#ph-title"), "Phones");
  assert.equal(await page.textContent(".ph-row small"), "Paired 24 Dec 2026 \u00b7 Connected");
  assert.equal(await page.locator(".ph-rename").count(), 0);
  await click(page, ".ph-remove");
  assert.equal((await calls(page, "phones_remove")).length, 1, "no question");
});

test("two devices: state, battery, and Remove asks first", PAIR, async (page) => {
  await go(page);
  assert.equal(await page.textContent("#ph-title"), "Phones and tablets");
  assert.deepEqual(await page.$$eval(".ph-row small", (s) => s.map((x) => x.textContent)),
    ["Connected, battery 80%", "Paired 24 December 2026", "Not connected", "Paired 24 December 2026"]);
  await page.locator(".ph-remove").nth(1).click();
  assert.equal(await page.textContent("#ph-gone-title"), "Remove Tablet?");
  assert.equal(await page.evaluate(() => document.activeElement.id), "ph-gone-no");
  await page.keyboard.press("Escape");
  assert.deepEqual(await calls(page, "phones_remove"), []);
  await page.locator(".ph-remove").nth(1).click();
  await click(page, "#ph-gone-yes");
  assert.deepEqual(await calls(page, "phones_remove"), [{ id: "b".repeat(64), withAdded: false }]);
});

const ADDED = { rule: true, phones: [
  { id: "a".repeat(64), name: "Phone", added: ["Tablet"] },
  { id: "b".repeat(64), name: "Tablet", added_with: "Phone" },
  { id: "c".repeat(64), name: "Laptop" }] };

test("a device that a phone let in says so", ADDED, async (page) => {
  await go(page);
  assert.deepEqual(await page.$$eval(".ph-row", (rows) => rows.map((r) => {
    const by = r.querySelector(".ph-by");
    return by && by.textContent;
  })), [null, "Added with Phone", null]);
});

test("removing a phone offers what it let in, and does it unless that is unticked", ADDED, async (page) => {
  await go(page);
  const remove = (n) => page.locator(".ph-remove").nth(n).click();
  await remove(1);
  assert.ok(!(await shows(page, "ph-gone-added")), "the tablet let nothing in");
  await click(page, "#ph-gone-no");
  await remove(0);
  assert.ok(await shows(page, "ph-gone-added"));
  assert.equal(await page.textContent("#ph-gone-names"), "Also remove Tablet");
  assert.equal(await page.textContent("#ph-gone-why"), "It was added with Phone.");
  assert.ok(await page.isChecked("#ph-gone-too"));
  assert.equal(await page.evaluate(() => document.activeElement.id), "ph-gone-no");
  await page.uncheck("#ph-gone-too");
  await click(page, "#ph-gone-no");
  // Ticked again: a no is not remembered.
  await remove(0);
  assert.ok(await page.isChecked("#ph-gone-too"));
  // It adds another one while the question is open.
  await page.evaluate(() => window.__phones.adds(0, { id: "d".repeat(64), name: "Watch" }));
  await settle(page);
  assert.equal(await page.textContent("#ph-gone-names"), "Also remove Tablet and Watch");
  assert.equal(await page.textContent("#ph-gone-why"), "They were added with Phone.");
  await click(page, "#ph-gone-yes");
  assert.deepEqual(await calls(page, "phones_remove"), [{ id: "a".repeat(64), withAdded: true }]);
  assert.deepEqual(await page.$$eval(".ph-name", (n) => n.map((x) => x.textContent)), ["Laptop"]);
});

test("removing a phone alone leaves what it let in", ADDED, async (page) => {
  await go(page);
  await page.locator(".ph-remove").nth(0).click();
  await page.uncheck("#ph-gone-too");
  await click(page, "#ph-gone-yes");
  assert.deepEqual(await calls(page, "phones_remove"), [{ id: "a".repeat(64), withAdded: false }]);
  assert.deepEqual(await page.$$eval(".ph-name", (n) => n.map((x) => x.textContent)), ["Tablet", "Laptop"]);
});

test("a device is renamed, and a name in use is refused", PAIR, async (page) => {
  await go(page);
  await page.locator(".ph-rename").nth(1).click();
  assert.equal(await page.inputValue("#ph-name"), "Tablet");
  await page.fill("#ph-name", "Phone");
  await page.keyboard.press("Enter");
  await settle(page);
  assert.equal(await page.textContent("#ph-name-no"), "Phone is already used for another device.");
  await page.fill("#ph-name", "Kitchen");
  await click(page, "#ph-name-save");
  assert.deepEqual(await page.$$eval(".ph-name", (n) => n.map((x) => x.textContent)), ["Phone", "Kitchen"]);
});

test("a second Phone is told apart before it is allowed", PAIR, async (page) => {
  await go(page);
  await page.evaluate(() => window.__phones.ask("Phone", false, "Phone 2"));
  await settle(page);
  assert.equal(await page.textContent("#ph-ask-text"),
    "A phone or tablet showed the code. Allow it only if it is yours.");
  assert.equal(await page.textContent("#ph-ask-same"),
    "You already have a device called Phone. This one becomes Phone 2.");
});

test("a question comes before whatever was open", PAIR, async (page) => {
  await go(page);
  for (const [opens, dialog] of [[".ph-remove", "ph-gone"], [".ph-rename", "ph-naming"]]) {
    await page.locator(opens).nth(1).click();
    assert.ok(await shows(page, dialog));
    await page.evaluate(() => window.__phones.ask("Phone", false, "Phone 2"));
    await settle(page);
    assert.ok(!(await shows(page, dialog)));
    assert.equal(await page.evaluate(() => document.activeElement.id), "ph-deny");
    await click(page, "#ph-deny");
  }
});

test("an empty name gives a device its own back, and the focus stays where it was", {
  rule: true, phones: [{ id: "a".repeat(64), name: "Phone" }, { id: "b".repeat(64), name: "Kitchen", own: "Tablet" }],
}, async (page) => {
  await go(page);
  const at = () => page.evaluate(() => document.activeElement.getAttribute("aria-label"));
  await page.locator(".ph-rename").nth(1).click();
  assert.equal(await page.textContent("#ph-name-own"), "It calls itself Tablet. Leave this empty to use that name.");
  await page.fill("#ph-name", "");
  await page.keyboard.press("Enter");
  await settle(page);
  assert.deepEqual(await calls(page, "phones_rename"), [{ id: "b".repeat(64), name: "" }]);
  assert.deepEqual(await page.$$eval(".ph-name", (n) => n.map((x) => x.textContent)), ["Phone", "Tablet"]);
  assert.equal(await at(), "Rename Tablet");
  // Another battery is no reason to lose it either.
  await page.evaluate(() => window.__phones.charge(0, 79));
  await settle(page);
  assert.equal(await at(), "Rename Tablet");
});

test("one device that was renamed can get its own name back", {
  rule: true, phones: [{ name: "Kitchen", own: "Phone" }],
}, async (page) => {
  await go(page);
  assert.equal(await page.locator(".ph-rename").count(), 1);
  assert.equal(await page.textContent(".ph-row small"), "Paired 24 Dec 2026 \u00b7 Connected");
});

test("Ring calls the phone and says that it rings", { rule: true, phones: [{}] }, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "ph-ring")));
  assert.ok(!(await shows(page, "ph-away")));
  assert.equal(await page.getAttribute(".ph-ring", "aria-label"), "Ring Galaxy S23 Ultra");
  await click(page, ".ph-ring");
  assert.deepEqual(await calls(page, "phones_ring"), [{ id: "ab".repeat(32) }]);
  assert.equal(await page.textContent("#ph-ring"), "Galaxy S23 Ultra is ringing.");
  assert.ok(await page.isEnabled(".ph-ring"), "it can be rung again");
  await click(page, '[data-page="general"]');
  await go(page);
  assert.ok(!(await shows(page, "ph-ring")), "an old answer does not stay");
});

test("a phone that does not pick up is said plainly", { rule: true, phones: [{}], picksUp: false }, async (page) => {
  await go(page);
  await click(page, ".ph-ring");
  assert.match(await page.textContent("#ph-ring"), /^Galaxy S23 Ultra did not answer\. .*clipboard sync or PC camera is on/);
  assert.ok(await page.isEnabled(".ph-ring"));
});

test("a phone that is not connected cannot be rung", { rule: true, phones: [{}] }, async (page) => {
  await go(page);
  await page.evaluate(() => window.__phones.disconnect());
  await settle(page);
  assert.ok(await page.isDisabled(".ph-ring"));
  assert.match(await page.getAttribute(".ph-ring", "title"), /^Not connected\./);
  assert.ok(await shows(page, "ph-away"));
  assert.match(await page.textContent("#ph-away"), /^A device can be rung only while its clipboard sync or PC camera is on, or Tether is open on it\.$/);
  assert.ok(await page.isEnabled(".ph-remove"));
  assert.deepEqual(await calls(page, "phones_ring"), []);
});

test("an unanswered call from the tray opens this page and says why",
  { rule: true, phones: [{ connected: false }] }, async (page) => {
    assert.ok(!(await shows(page, "page-phones")));
    await page.evaluate(() => window.__phones.unanswered("No device is connected."));
    await settle(page);
    assert.ok(await shows(page, "page-phones"));
    assert.equal(await page.textContent("#ph-ring"), "No device is connected.");
    assert.deepEqual(await calls(page, "phones_state"), [{ opened: true }]);
  });

test("a window opened for an unanswered call starts on this page",
  { rule: true, phones: [{}], notice: "Galaxy S23 Ultra did not answer." }, async (page) => {
    await settle(page);
    assert.ok(await shows(page, "page-phones"));
    assert.equal(await page.textContent("#ph-ring"), "Galaxy S23 Ultra did not answer.");
  });

test("warnings show only when true", { keyLost: true, publicNetwork: true, rule: true }, async (page) => {
  await go(page);
  for (const id of ["ph-key", "ph-public"]) assert.ok(await shows(page, id), id);
  assert.ok(!(await shows(page, "ph-norule")));
});

test("a missing rule is said, with the same Allow button", { phones: [{ connected: false }] }, async (page) => {
  await go(page);
  assert.ok(await shows(page, "ph-norule"));
  assert.ok(await shows(page, "ph-explain"));
  assert.deepEqual(await buttons(page), ["Allow and show the code"]);
  await click(page, "#ph-allow");
  assert.ok(!(await shows(page, "ph-norule")));
  assert.ok(await shows(page, "ph-qr"));
});

const asked = async (page, name, wait = false) => {
  await go(page);
  await click(page, "#ph-show");
  await page.evaluate(([n, w]) => window.__phones.ask(n, w), [name, wait]);
  await settle(page);
};

test("a phone is let in only by pressing Allow", { rule: true }, async (page) => {
  await asked(page, "<b>Galaxy</b> S23");
  assert.ok(await shows(page, "ph-ask"));
  assert.equal(await page.textContent("#ph-ask-title"), "Allow <b>Galaxy</b> S23?");
  assert.equal(await page.$$eval("#ph-ask-title b", (b) => b.length), 0);
  assert.equal(await page.textContent("#ph-ask-text"), "A phone showed the code. Allow it only if it is yours.");
  assert.equal(await page.evaluate(() => document.activeElement.id), "ph-deny");
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.id), "ph-yes");
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.id), "ph-deny");
  assert.deepEqual(await calls(page, "phones_answer"), []);
  await click(page, "#ph-yes");
  assert.deepEqual(await calls(page, "phones_answer"), [{ id: 1, allow: true }]);
  assert.ok(!(await shows(page, "ph-ask")));
  assert.equal(await page.textContent(".ph-name"), "<b>Galaxy</b> S23");
});

test("Enter, Escape and Don't allow all say no", { rule: true }, async (page) => {
  await asked(page, "Phone");
  await page.keyboard.press("Enter");
  await settle(page);
  await page.evaluate(() => window.__phones.ask("Phone"));
  await settle(page);
  await page.keyboard.press("Escape");
  await settle(page);
  await page.evaluate(() => window.__phones.ask("Phone"));
  await settle(page);
  await click(page, "#ph-deny");
  assert.deepEqual(await calls(page, "phones_answer"),
    [{ id: 1, allow: false }, { id: 2, allow: false }, { id: 3, allow: false }]);
  assert.ok(!(await shows(page, "ph-list")));
});

const focused = (page) => page.evaluate(() => document.activeElement.id);
const WAIT = "This PC was just used from a phone, so Allow does not work yet. It will in half a minute at most. Press it here on the PC: a phone cannot.";
const HERE = "Press Allow here on the PC: a phone cannot.";

test("Allow waits after a phone has used the PC, says why, and works by itself afterwards", { rule: true }, async (page) => {
  await asked(page, "Phone", true);
  assert.ok(await page.isDisabled("#ph-yes"));
  assert.equal(await page.textContent("#ph-ask-wait"), WAIT);
  assert.ok(await page.isEnabled("#ph-deny"));
  assert.equal(await focused(page), "ph-deny");
  await page.keyboard.press("Tab");
  assert.equal(await focused(page), "ph-deny", "the focus stays inside the box");
  await page.evaluate(() => document.getElementById("ph-yes").click());
  assert.deepEqual(await calls(page, "phones_answer"), []);
  await page.evaluate(() => window.__phones.waited());
  await settle(page);
  assert.ok(await page.isEnabled("#ph-yes"));
  assert.equal(await page.textContent("#ph-ask-wait"), HERE);
  await page.keyboard.press("Tab");
  assert.equal(await focused(page), "ph-yes");
  await page.keyboard.press("Enter");
  await settle(page);
  assert.deepEqual(await calls(page, "phones_answer"), [{ id: 1, allow: true }]);
  // The next question starts anew.
  await page.evaluate(() => window.__phones.ask("Phone"));
  await settle(page);
  assert.ok(!(await shows(page, "ph-ask-wait")));
  assert.ok(await page.isEnabled("#ph-yes"));
});

test("Don't allow works at once also while Allow waits", { rule: true }, async (page) => {
  await asked(page, "Phone", true);
  await click(page, "#ph-deny");
  assert.deepEqual(await calls(page, "phones_answer"), [{ id: 1, allow: false }]);
  assert.ok(!(await shows(page, "ph-ask")));
});

test("the keys for media and volume, which a phone has too, press nothing", { rule: true }, async (page) => {
  await asked(page, "Phone");
  await page.keyboard.press("Tab");
  assert.equal(await focused(page), "ph-yes");
  for (const key of ["MediaPlayPause", "MediaTrackNext", "AudioVolumeUp", "AudioVolumeMute"]) await page.keyboard.press(key);
  await settle(page);
  assert.deepEqual(await calls(page, "phones_answer"), []);
  assert.ok(await shows(page, "ph-ask"));
});

test("an unanswered question goes away", { rule: true }, async (page) => {
  await asked(page, "Phone");
  await page.evaluate(() => window.__phones.giveUp());
  await settle(page);
  assert.ok(!(await shows(page, "ph-ask")));
  assert.deepEqual(await calls(page, "phones_answer"), []);
});

test("leaving the page ends pairing", { rule: true }, async (page) => {
  await go(page);
  await click(page, "#ph-show");
  await click(page, '[data-page="audio"]');
  assert.equal((await calls(page, "phones_leave")).length, 1);
  await click(page, '[data-page="general"]');
  assert.equal((await calls(page, "phones_leave")).length, 1, "only when leaving Phones");
  await go(page);
  assert.ok(!(await shows(page, "ph-qr")));
  assert.deepEqual(await buttons(page), ["Show the code"]);
});

test("a hidden window ends pairing", { rule: true }, async (page) => {
  await go(page);
  await click(page, "#ph-show");
  await page.evaluate(() => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await settle(page);
  assert.equal((await calls(page, "phones_cancel")).length, 1);
  assert.ok(!(await shows(page, "ph-qr")));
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

test("TV mode starts as it always was, and saves each choice", {}, async (page) => {
  await go(page);
  assert.deepEqual(await page.$$eval("#ph-tv select", (all) => all.map((s) => s.value)), ["second_only", "off", ""]);
  assert.ok(!(await shows(page, "ph-tv-color-row")));
  assert.ok(!(await shows(page, "ph-tv-missing")));
  await page.selectOption("#ph-tv-screen", "keep");
  await page.selectOption("#ph-tv-sound", "tv");
  await page.selectOption("#ph-tv-lights", "color");
  await settle(page);
  assert.deepEqual((await calls(page, "phones_set_tv")).at(-1), { screen: "keep", lights: "color", sound: "tv" });
  await page.fill("#ph-tv-color", "#112233");
  await page.press("#ph-tv-color", "Enter");
  await settle(page);
  assert.deepEqual((await calls(page, "phones_set_tv_color")).at(-1), { effect: "Solid Color", color: "#112233" });
  await page.selectOption("#ph-tv-sound", "");
  await settle(page);
  assert.equal((await calls(page, "phones_set_tv")).at(-1).sound, null);
});

const away = { tv: { sound: { id: "gone", name: "Bedroom TV" }, missing: true } };
test("a TV sound that is not there is still named, and said so", away, async (page) => {
  await go(page);
  assert.equal(await page.inputValue("#ph-tv-sound"), "gone");
  assert.equal(await page.textContent("#ph-tv-sound option:checked"), "Bedroom TV (not there now)");
  assert.ok(await shows(page, "ph-tv-missing"));
});

test("TV mode offers no lights without SignalRGB", { noLights: true, tv: { lights: "color" } }, async (page) => {
  await go(page);
  assert.ok(await shows(page, "ph-tv"));
  assert.ok(!(await shows(page, "ph-tv-lights-row")));
  assert.ok(!(await shows(page, "ph-tv-color-row")));
});

test("the phone may see the screen only once it is switched on", {}, async (page) => {
  await go(page);
  const on = () => page.getAttribute("#ph-screen", "aria-checked");
  assert.equal(await on(), "false");
  await click(page, "#ph-screen");
  await page.waitForFunction(() => document.getElementById("ph-screen").getAttribute("aria-checked") === "true");
  await click(page, "#ph-screen");
  await page.waitForFunction(() => document.getElementById("ph-screen").getAttribute("aria-checked") === "false");
});

const admin = (page) => page.evaluate(() => {
  const its = (id) => document.getElementById(id);
  return {
    on: its("ph-admin").getAttribute("aria-checked"), off: its("ph-admin").getAttribute("aria-disabled"),
    note: its("ph-admin-note").textContent,
  };
});
/** With the mouse, also while it does nothing: `click` waits until something can be pressed. */
const press = async (page) => {
  await page.click("#ph-admin", { force: true });
  await settle(page);
};
const NOTHING = { on: "false", off: "false", note: "" };
const ON = { on: "true", off: "false", note: "" };

test("administrator windows are off until the switch is pressed here, and off again at once", {}, async (page) => {
  await go(page);
  assert.deepEqual(await admin(page), NOTHING);
  const words = await page.textContent("#ph-admin-row");
  assert.match(words, /Let the phone control administrator windows/);
  assert.match(words, /For programs that run as administrator\. While this is on, whoever uses a paired phone can change anything on this PC\./);
  await click(page, "#ph-admin");
  assert.deepEqual(await admin(page), ON);
  await click(page, "#ph-admin");
  assert.deepEqual(await admin(page), NOTHING);
  assert.deepEqual(await calls(page, "phones_set_admin"), [{ on: true }, { on: false }]);
});

test("while a phone has just used this PC the switch waits, says why, and then works by itself", {
  admin: { wait: 1 },
}, async (page) => {
  await go(page);
  let is = await admin(page);
  assert.equal(is.off, "true");
  assert.match(is.note, /^This PC was just used from a phone, so this cannot be turned on yet\./);
  assert.match(is.note, /a phone cannot\.$/);
  await page.locator("#ph-admin").focus();
  await page.keyboard.press("Enter");
  await press(page);
  assert.deepEqual(await calls(page, "phones_set_admin"), []);
  await page.evaluate(() => window.__phones.uses(0));
  await page.waitForTimeout(1100);
  assert.deepEqual(await admin(page), NOTHING);
  // One look, and none after it.
  const looks = (await calls(page, "phones_state")).length;
  assert.equal(looks, 2);
  await page.waitForTimeout(1300);
  assert.equal((await calls(page, "phones_state")).length, looks);
});

test("used from a phone since the page was drawn, the switch stays off and says why", {}, async (page) => {
  await go(page);
  await page.evaluate(() => window.__phones.uses(30));
  await click(page, "#ph-admin");
  const is = await admin(page);
  assert.deepEqual([is.on, is.off], ["false", "true"]);
  assert.match(is.note, /^This PC was just used from a phone/);
});

test("on, it can be turned off however much a phone does", { admin: { says: "on", wait: 30 } }, async (page) => {
  await go(page);
  assert.deepEqual(await admin(page), ON);
  await click(page, "#ph-admin");
  assert.deepEqual(await calls(page, "phones_set_admin"), [{ on: false }]);
  assert.equal((await admin(page)).on, "false");
});

test("while Windows asks it can be turned off again", { asks: true }, async (page) => {
  await go(page);
  await click(page, "#ph-admin");
  assert.deepEqual(await admin(page), { on: "true", off: "false", note: "Waiting for Windows\u2026" });
  await click(page, "#ph-admin");
  assert.deepEqual(await admin(page), NOTHING);
  await page.evaluate(() => window.__phones.windows());
  await settle(page);
  assert.deepEqual(await admin(page), NOTHING);
});

test("a no to Windows, a helper that fails and a restart are each said in a sentence", {}, async (page) => {
  await go(page);
  for (const [says, note] of [
    ["refused", "Windows did not get permission, so this stays off."],
    ["failed", "The helper for this could not start, so this stays off."],
    ["ended", "This stopped by itself. Turn it on again here."],
    ["restarted", "Off since the restart. Turn it on again here."],
  ]) {
    await page.evaluate((s) => window.__phones.admin({ says: s }), says);
    await settle(page);
    assert.deepEqual(await admin(page), { on: "false", off: "false", note });
  }
  await click(page, "#ph-admin");
  assert.deepEqual(await admin(page), ON);
});

test("with Tether as administrator the switch only says so", { admin: { says: "admin" } }, async (page) => {
  await go(page);
  const is = await admin(page);
  assert.deepEqual([is.on, is.off], ["false", "true"]);
  assert.match(is.note, /^Tether itself runs as administrator, and then a phone has no mouse and keyboard\./);
  await press(page);
  assert.deepEqual(await calls(page, "phones_set_admin"), []);
});

test("where Windows makes no difference there is no such switch", { admin: null }, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "ph-admin-row")) && (await shows(page, "ph-screen")));
});

const heat = (page) => page.evaluate(() => {
  const its = (id) => document.getElementById(id);
  return {
    on: its("ph-heat").getAttribute("aria-checked"), off: its("ph-heat").getAttribute("aria-disabled"),
    note: its("ph-heat-note").textContent,
  };
});
/** The driver's row: its button, whether that does nothing, and what is said under it. */
const driver = (page) => page.evaluate(() => {
  const its = (id) => document.getElementById(id);
  if (!its("ph-driver-row").offsetParent) return null;
  const get = its("ph-driver-get");
  return { button: get.textContent, off: get.getAttribute("aria-disabled"), note: its("ph-driver-note").textContent };
});
const pressAt = async (page, id) => {
  await page.click("#" + id, { force: true });
  await settle(page);
};

test("the temperature is off until the switch is pressed here, and off again at once", {}, async (page) => {
  await go(page);
  assert.deepEqual(await heat(page), NOTHING);
  assert.equal(await driver(page), null, "nothing about a driver that is there");
  const words = await page.textContent("#ph-heat-part");
  assert.match(words, /Show the processor\u2019s temperature on the phone/);
  assert.match(words, /a small part of Tether with these rights reads it, and nothing else\./);
  await page.locator("#ph-heat").focus();
  await page.keyboard.press("Space");
  await settle(page);
  assert.deepEqual(await heat(page), ON);
  await click(page, "#ph-heat");
  assert.deepEqual(await heat(page), NOTHING);
  assert.deepEqual(await calls(page, "phones_set_heat"), [{ on: true }, { on: false }]);
});

test("while a phone has just used this PC neither the temperature nor its driver can be had", {
  heat: { says: "off", wait: 1 },
}, async (page) => {
  await go(page);
  let is = await heat(page);
  assert.equal(is.off, "true");
  assert.match(is.note, /^This PC was just used from a phone, so this cannot be turned on yet\./);
  await pressAt(page, "ph-heat");
  assert.deepEqual(await calls(page, "phones_set_heat"), []);
  await page.evaluate(() => window.__phones.uses(0));
  await page.waitForTimeout(1100);
  assert.deepEqual(await heat(page), NOTHING);

  await page.evaluate(() => window.__phones.heat({ says: "missing", wait: 1 }));
  await settle(page);
  is = await driver(page);
  assert.equal(is.off, "true");
  assert.match(is.note, /^This PC was just used from a phone, so the driver cannot be installed yet\./);
  await page.locator("#ph-driver-get").focus();
  await page.keyboard.press("Enter");
  await pressAt(page, "ph-driver-get");
  assert.deepEqual(await calls(page, "phones_install_driver"), []);
  await page.evaluate(() => window.__phones.uses(0));
  await page.waitForTimeout(1100);
  assert.deepEqual(await driver(page), { button: "Install the driver", off: "false", note: "" });
});

test("on, the temperature can be turned off however much a phone does", {
  heat: { says: "on", on: true, wait: 30 },
}, async (page) => {
  await go(page);
  assert.deepEqual(await heat(page), ON);
  await click(page, "#ph-heat");
  assert.deepEqual(await calls(page, "phones_set_heat"), [{ on: false }]);
  assert.equal((await heat(page)).on, "false");
});

test("each way the temperature can be is said in a sentence", {}, async (page) => {
  await go(page);
  for (const [says, on, off, note] of [
    ["starting", true, "false", "Waiting for Windows\u2026"],
    ["empty", true, "false", "This is on, but the driver gives no temperature now. Another program may be using it."],
    ["restarted", false, "false", "Off since the restart. Turn it on again here."],
    ["refused", false, "false", "Windows did not get permission, so this stays off."],
    ["failed", false, "false", "The part that reads it could not start, so this stays off."],
    ["ended", false, "false", "This stopped by itself. Turn it on again here."],
    ["processor", false, "true", "Not on this processor: Tether can read it only from AMD Ryzen and its relatives."],
    ["missing", false, "true", "This needs a driver first."],
    ["stopped", false, "true", "This needs a driver that runs."],
    // Its driver went away while it was on: off always works.
    ["missing", true, "false", "This needs a driver first."],
  ]) {
    await page.evaluate((is) => window.__phones.heat(is), { says, on });
    await settle(page);
    assert.deepEqual(await heat(page), { on: String(on), off, note }, says);
    assert.equal((await driver(page)) !== null, says === "missing" || says === "stopped", says);
  }
});

test("on a processor without it the switch only says so", { heat: { says: "processor", wait: 30 } }, async (page) => {
  await go(page);
  assert.match((await heat(page)).note, /^Not on this processor/);
  await pressAt(page, "ph-heat");
  assert.deepEqual(await calls(page, "phones_set_heat"), []);
});

test("without the driver: who makes it and what it can do, then one press, then the switch", {
  heat: { says: "missing" },
}, async (page) => {
  await go(page);
  assert.deepEqual(await driver(page), { button: "Install the driver", off: "false", note: "" });
  const words = await page.textContent("#ph-driver-about");
  assert.match(words, /^PawnIO, made by namazso, is a driver that lets programs read a PC\u2019s hardware\. /);
  assert.match(words, /It can reach deep into this PC, and the anti-cheat of some games may object to it\.$/);
  assert.deepEqual(await calls(page, "phones_install_driver"), [], "nothing without a press");
  await page.locator("#ph-driver-get").focus();
  await page.keyboard.press("Enter");
  await settle(page);
  assert.deepEqual(await driver(page), { button: "Install the driver", off: "true", note: "Downloading\u2026" });
  // A second press meanwhile.
  await pressAt(page, "ph-driver-get");
  await page.evaluate(() => window.__phones.step());
  await settle(page);
  assert.equal((await driver(page)).note, "Installing. Windows may ask you to allow it.");
  await page.evaluate(() => window.__phones.step());
  await settle(page);
  assert.equal((await calls(page, "phones_install_driver")).length, 1);
  assert.equal(await driver(page), null);
  // Not turned on by itself, and the keyboard is where it goes on.
  assert.deepEqual(await heat(page), { on: "false", off: "false", note: "The driver is installed. Now turn this on." });
  assert.equal(await page.evaluate(() => document.activeElement.id), "ph-heat");
  await page.keyboard.press("Enter");
  await settle(page);
  assert.deepEqual(await heat(page), ON);
});

test("a half-removed copy is cleaned up only with one more press", {
  heat: { says: "missing" }, installs: ["blocked", "done"],
}, async (page) => {
  await go(page);
  const steps = async () => {
    for (let i = 0; i < 2; i++) {
      await page.evaluate(() => window.__phones.step());
      await settle(page);
    }
  };
  await click(page, "#ph-driver-get");
  await steps();
  assert.deepEqual(await driver(page), { button: "Clean up and install", off: "false",
    note: "A half-removed copy of PawnIO is in the way. Tether can clean it up and then install the driver." });
  assert.deepEqual(await calls(page, "phones_clean_driver"), []);
  await click(page, "#ph-driver-get");
  await steps();
  assert.equal((await calls(page, "phones_clean_driver")).length, 1);
  assert.equal(await driver(page), null);
});

const INSTALL_ENDS = [
  ["refused", /^Windows did not get permission, so nothing was installed\.$/],
  ["offline", /^The driver could not be downloaded\. Check the internet connection, then try again\.$/],
  ["wrong", /^What was downloaded is not the file that Tether knows, so it was not opened\.$/],
  ["restart", /^Restart this PC\. /],
  ["failed", /^The driver could not be installed\. /],
];
test("each way the installing can end is said, and it can be pressed again", { heat: { says: "missing" } }, async (page) => {
  await go(page);
  for (const [install, note] of INSTALL_ENDS) {
    await page.evaluate((i) => window.__phones.heat({ install: i }), install);
    await settle(page);
    const is = await driver(page);
    assert.match(is.note, note);
    assert.deepEqual([is.button, is.off], ["Install the driver", "false"]);
  }
  await page.evaluate(() => window.__phones.heat({ says: "stopped", install: "idle" }));
  await settle(page);
  assert.equal(await page.textContent("#ph-driver-title"), "The driver does not run");
  assert.match((await driver(page)).note, /^It is installed\. Restart this PC first;/);
});

// The switch for the downloads, and how the download manager stands.
const EXE = "D:\\Tools\\Gopeed Custom\\gopeed.exe";
const down = (page) => page.evaluate(() => {
  const its = (id) => document.getElementById(id);
  const seen = (id) => (its(id).offsetParent ? its(id).textContent : null);
  return {
    on: its("ph-down-on").getAttribute("aria-checked"), off: its("ph-down-on").getAttribute("aria-disabled"),
    dot: its("ph-down-dot").className, title: seen("ph-down-title"), text: seen("ph-down-text"),
    path: seen("ph-down-path"), button: seen("ph-down-do"),
  };
});
const RUNS = { off: "false", dot: "dot ok", title: "Gopeed Custom found", text: "It is running.", button: null };

test("the downloads are off until the person turns them on for the program shown", {}, async (page) => {
  assert.deepEqual(await calls(page, "phones_downloads"), []);
  await go(page);
  assert.deepEqual(await down(page), { ...RUNS, on: "false", path: EXE });
  assert.ok((await page.textContent("#ph-down")).includes(
    "See, add, pause and delete the downloads of Gopeed Custom from a paired phone."));
  await page.locator("#ph-down-on").focus();
  await page.keyboard.press("Space");
  await settle(page);
  assert.deepEqual(await down(page), { ...RUNS, on: "true", path: null });
  // It can still be looked up.
  assert.equal(await page.getAttribute("#ph-down-state", "title"), EXE);
  await click(page, "#ph-down-on");
  assert.deepEqual(await down(page), { ...RUNS, on: "false", path: EXE });
  assert.deepEqual(await calls(page, "phones_set_downloads"), [{ path: EXE }, { path: null }]);
});

test("without the download manager the switch waits, and looking again finds it", {
  down: { says: "missing", path: null },
}, async (page) => {
  await go(page);
  assert.deepEqual(await down(page), {
    on: "false", off: "true", dot: "dot warn", title: "Gopeed Custom not found", path: null, button: "Look again",
    text: "Install Gopeed Custom on this PC, then look again. The ordinary Gopeed does not work with Tether.",
  });
  await pressAt(page, "ph-down-on");
  assert.deepEqual(await calls(page, "phones_set_downloads"), []);
  await click(page, "#ph-down-do");
  assert.equal((await down(page)).title, "Gopeed Custom not found");
  await page.evaluate((path) => window.__phones.down({ says: "stopped", path }), EXE);
  await page.locator("#ph-down-do").focus();
  await page.keyboard.press("Enter");
  await settle(page);
  assert.deepEqual(await down(page), { ...RUNS, on: "false", text: "It is not running.", path: EXE });
  assert.equal(await page.evaluate(() => document.activeElement.id), "ph-down-on");
  await click(page, "#ph-down-on");
  assert.equal((await down(page)).text, "It is not running. A phone can start it.");
});

test("it can be turned off while the download manager is gone", {
  down: { on: true, says: "missing", path: null },
}, async (page) => {
  await go(page);
  assert.deepEqual([(await down(page)).on, (await down(page)).off], ["true", "false"]);
  await click(page, "#ph-down-on");
  assert.deepEqual([(await down(page)).on, (await down(page)).off], ["false", "true"]);
});

test("another program is never taken by itself", { down: { on: true } }, async (page) => {
  await go(page);
  const other = "C:\\Temp\\gopeed.exe";
  await page.evaluate((path) => window.__phones.down({ says: "another", path }), other);
  // The person comes back to the window.
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await settle(page);
  const is = await down(page);
  assert.deepEqual([is.on, is.dot, is.title, is.path, is.button],
    ["true", "dot warn", "Another Gopeed Custom", other, "Use this one"]);
  assert.match(is.text, /^This is not the one you turned this on for/);
  await click(page, "#ph-down-do");
  assert.deepEqual(await calls(page, "phones_set_downloads"), [{ path: other }]);
  assert.deepEqual(await down(page), { ...RUNS, on: "true", path: null });
});

test("one that came while the page was open is shown first", {}, async (page) => {
  await go(page);
  const other = "C:\\Temp\\gopeed.exe";
  await page.evaluate((path) => window.__phones.down({ path }), other);
  await click(page, "#ph-down-on");
  assert.deepEqual(await down(page), { ...RUNS, on: "false", path: other });
  await click(page, "#ph-down-on");
  assert.equal((await down(page)).on, "true");
});

test("one that runs without its pipe says what to do", { down: { on: true, says: "closed" } }, async (page) => {
  await go(page);
  const is = await down(page);
  assert.deepEqual([is.on, is.dot, is.button], ["true", "dot warn", "Look again"]);
  assert.match(is.text, /Quit Gopeed Custom and start it again/);
});

test("a choice that was not saved is said", { notSaved: true }, async (page) => {
  await go(page);
  await click(page, "#ph-down-on");
  await settle(page);
  assert.match(await page.textContent("#ph-error"), /could not be saved/);
  assert.equal((await down(page)).on, "true");
});

test("where there are no downloads there is no such part", { down: null }, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "ph-down")) && (await shows(page, "ph-screen")));
});

test("where there is no such driver there is no such part", { heat: null }, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "ph-heat-part")) && (await shows(page, "ph-screen")));
});

test("a monitor may take the phone's shape only once it is switched on", { shape: false }, async (page) => {
  await go(page);
  const on = (is) => page.waitForFunction(
    (v) => document.getElementById("ph-shape").getAttribute("aria-checked") === v, String(is));
  await on(false);
  await click(page, "#ph-shape");
  await on(true);
  assert.deepEqual((await calls(page, "phones_set_shape")).at(-1), { on: true });
  await click(page, "#ph-shape");
  await on(false);
  assert.ok(!(await shows(page, "ph-shapes-row")), "nothing to forget yet");
});

test("without a monitor that can, nothing is said about shapes", {}, async (page) => {
  await go(page);
  assert.ok(await shows(page, "ph-screen"));
  assert.ok(!(await shows(page, "ph-shape-row")) && !(await shows(page, "ph-shapes-row")));
});

test("one switch lets phones and tablets change the screen's size, in words for all ways", { shape: false }, async (page) => {
  await go(page);
  const words = await page.textContent("#l-shape");
  assert.match(words, /^Let phones and tablets change the screen\u2019s size while they watch/);
  assert.match(words, /PC resolution.*Match phone.*Match tablet/);
});

test("what Windows did not put back stands here until it is closed", {
  shape: true, note: "Windows kept 120 Hz on this screen. You can change it in Windows\u2019 display settings.",
}, async (page) => {
  await go(page);
  assert.match(await page.textContent("#ph-note"), /^Windows kept 120 Hz/);
  assert.ok(!(await shows(page, "ph-note-back")), "Tether has done what it can");
  await click(page, "#ph-note-open");
  assert.equal((await calls(page, "screen_settings")).length, 1);
  await click(page, "#ph-note-close");
  await page.waitForFunction(() => document.getElementById("ph-note-row").hidden);
});

test("a screen that is not back can be put back from here as well", {
  shape: true, shaped: true, note: "The screen is not as it was before",
}, async (page) => {
  await go(page);
  await click(page, "#ph-note-back");
  await page.waitForFunction(() => document.getElementById("ph-note-row").hidden);
  assert.equal((await calls(page, "screen_shape_back")).length, 1);
});

test("the sizes added for phones can be forgotten", { shape: true, shapeSizes: true }, async (page) => {
  await go(page);
  assert.ok(await shows(page, "ph-shapes-row"));
  await click(page, "#ph-forget-shapes");
  await page.waitForFunction(() => document.getElementById("ph-shapes-row").hidden);
});

test("sizes that stay are said", { shape: true, shapeSizes: true, keepsSizes: true }, async (page) => {
  await go(page);
  await click(page, "#ph-forget-shapes");
  await settle(page);
  assert.match(await page.textContent("#ph-error"), /Not all of them/);
  assert.ok(await shows(page, "ph-shapes-row"));
});

const PAD = {
  missing: ["A driver is missing", "Games see your phone as a controller only with ViGEmBus. Install it, then try again.", true],
  old: ["The driver is too old", "Games see your phone as a controller only with ViGEmBus. Install it, then try again.", true],
  off: ["The driver is off", "Restart this PC, then try again.", false],
  ready: ["Ready", "Open Gamepad on your phone to play.", false],
  admin: ["Tether runs as administrator", "Quit Tether and start it normally, then open Gamepad on your phone.", false],
};
const pad = async (page) => [
  await page.textContent("#ph-pad-title"), await page.textContent("#ph-pad-about"), await shows(page, "ph-pad-get"),
];

for (const [driver, wanted] of Object.entries(PAD)) {
  test("the gamepad's driver: " + driver, { driver }, async (page) => {
    assert.deepEqual(await calls(page, "phones_gamepad"), [], "not asked before the page is open");
    await go(page);
    assert.ok(await shows(page, "ph-pad"));
    assert.deepEqual(await pad(page), wanted);
    assert.equal((await calls(page, "phones_gamepad")).length, 1);
    assert.deepEqual(await calls(page, "phones_gamepad_page"), [], "no browser without a click");
    const under = await page.evaluate(() => {
      const heads = [...document.querySelectorAll("#page-phones h2")].filter((h) => h.offsetParent);
      const names = heads.map((h) => h.textContent);
      return names.slice(names.indexOf("Screen"), names.indexOf("Screen") + 3);
    });
    assert.deepEqual(under, ["Screen", "Downloads", "Gamepad"]);
    if (!wanted[2]) return;
    await click(page, "#ph-pad-get");
    assert.equal((await calls(page, "phones_gamepad_page")).length, 1);
  });
}

test("the driver is asked for again when a phone was refused, and when the page opens again",
  { driver: "ready" }, async (page) => {
    await page.evaluate(() => window.__phones.padRefused("off"));
    await settle(page);
    assert.deepEqual(await calls(page, "phones_gamepad"), [], "nobody looks at the page");
    await go(page);
    assert.deepEqual(await pad(page), PAD.off);
    await page.evaluate(() => window.__phones.padRefused("missing"));
    await settle(page);
    assert.deepEqual(await pad(page), PAD.missing);
    // Whatever else happens on the page does not ask.
    await click(page, "#ph-screen");
    await page.evaluate(() => window.__phones.pair({}));
    await settle(page);
    assert.equal((await calls(page, "phones_gamepad")).length, 2);
    await click(page, '[data-page="general"]');
    await page.evaluate(() => window.__phones.padRefused("ready"));
    await settle(page);
    assert.equal((await calls(page, "phones_gamepad")).length, 2);
    await go(page);
    assert.deepEqual(await pad(page), PAD.ready);
  });

test("back from installing the driver, the page asks again", { driver: "missing" }, async (page) => {
  const back = () => page.evaluate(() => window.dispatchEvent(new Event("focus")));
  const seen = (hidden) => page.evaluate((h) => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => h });
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
  const times = async () => (await calls(page, "phones_gamepad")).length;
  await back();
  await seen(true);
  await seen(false);
  assert.equal(await times(), 0, "the page is not open");
  await go(page);
  assert.deepEqual(await pad(page), PAD.missing);
  const before = await times();
  await page.evaluate(() => window.__phones.setDriver("off"));
  await seen(true);
  await settle(page);
  assert.equal(await times(), before, "nobody sees it");
  await seen(false);
  await settle(page);
  assert.deepEqual(await pad(page), PAD.off);
  await page.evaluate(() => window.__phones.setDriver("ready"));
  await back();
  await settle(page);
  assert.deepEqual(await pad(page), PAD.ready);
  const last = await times();
  await click(page, '[data-page="general"]');
  await back();
  await seen(true);
  await seen(false);
  assert.equal(await times(), last, "the page is closed again");
});

test("without an answer about the driver nothing is claimed", { driver: "fails" }, async (page) => {
  await go(page);
  assert.ok(!(await shows(page, "ph-pad")));
  assert.ok(!(await shows(page, "ph-error")));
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
  for (const scheme of ["dark", "black", "light"]) {
    fs.mkdirSync(path.join(OUT, scheme), { recursive: true });
    for (const [name, config, show, viewport] of [
      ["pc-set-phones", { rule: true, phones: [{}] }, "#ph-show", { width: 780, height: 600 }],
      ["pc-set-phones-full", { rule: true, phones: [{}] }, "#ph-show", { width: 780, height: 820 }],
      ["pc-set-phones-idle", { rule: true, phones: [{}] }, null, { width: 780, height: 600 }],
      ["pc-set-phones-explain", {}, "#ph-show", { width: 780, height: 600 }],
      ["pc-set-phones-narrow", { rule: true, phones: [{}] }, "#ph-show", { width: 680, height: 440 }],
      ["pc-set-shape", { rule: true, phones: [{}], screen: true, shape: true, shapeSizes: true }, null,
        { width: 780, height: 1180 }],
      ["pc-set-note", { rule: true, phones: [{}], screen: true, shape: true, shaped: true,
        note: "Windows kept 120 Hz on this screen. You can change it in Windows\u2019 display settings." }, null, { width: 780, height: 1180 }],
      ["pc-set-tv", { rule: true, phones: [{}] }, null, { width: 780, height: 1180 }],
      ["pc-set-tv-chosen", { rule: true, phones: [{}], tv: { lights: "color", ...away.tv } }, null,
        { width: 780, height: 1180 }],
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
  // Each state of the switch for administrator windows.
  for (const scheme of ["dark", "black", "light"]) {
    for (const [name, admin, viewport] of [
      ["off", {}], ["on", { says: "on" }], ["waits", { wait: 30 }], ["starting", { says: "starting" }],
      ["restarted", { says: "restarted" }], ["refused", { says: "refused" }], ["failed", { says: "failed" }],
      ["ended", { says: "ended" }], ["as-admin", { says: "admin" }], ["waits-narrow", { wait: 30 }, { width: 680, height: 440 }],
    ]) {
      const page = await open(browser, "index.html", { scheme, viewport: viewport || { width: 780, height: 500 }, scale: 1.5,
        config: { phones: { rule: true, phones: [{}], screen: true, shape: true, admin } } });
      await go(page);
      await page.evaluate(() => document.getElementById("ph-admin-row").scrollIntoView({ block: "center" }));
      await page.mouse.move(1, 1);
      await page.screenshot({ path: path.join(OUT, scheme, "pc-admin-" + name + ".png") });
      await page.context().close();
    }
  }
  // Each state of the switch for the processor's temperature, and of its driver's button.
  const NO = { says: "missing" };
  for (const scheme of ["dark", "black", "light"]) {
    for (const [name, is, viewport] of [
      ["off", {}], ["on", { says: "on", on: true }], ["waits", { wait: 30 }],
      ["starting", { says: "starting", on: true }], ["empty", { says: "empty", on: true }],
      ["restarted", { says: "restarted" }], ["refused", { says: "refused" }], ["failed", { says: "failed" }],
      ["ended", { says: "ended" }], ["processor", { says: "processor" }], ["missing", NO],
      ["missing-waits", { ...NO, wait: 30 }], ["stopped", { says: "stopped" }], ["installed", { install: "done" }],
      ...["downloading", "installing", "blocked", ...INSTALL_ENDS.map((e) => e[0])]
        .map((install) => ["install-" + install, { ...NO, install }]),
      ["missing-narrow", NO, { width: 680, height: 440 }],
      ["blocked-narrow", { ...NO, install: "blocked" }, { width: 680, height: 440 }],
    ]) {
      const page = await open(browser, "index.html", { scheme, viewport: viewport || { width: 780, height: 500 }, scale: 1.5,
        config: { phones: { rule: true, phones: [{}], heat: is } } });
      await go(page);
      await page.evaluate(() => document.getElementById("ph-heat-part").scrollIntoView({ block: "center" }));
      await page.mouse.move(1, 1);
      await page.screenshot({ path: path.join(OUT, scheme, "pc-heat-" + name + ".png") });
      if (page.problems.length) {
        failed += 1;
        console.log(page.problems.join("\n"));
      }
      await page.context().close();
    }
  }
  // The switch for the downloads, with each way the download manager can stand.
  for (const scheme of ["dark", "black", "light"]) {
    const [on, narrow] = [{ on: true }, { width: 680, height: 440 }];
    const other = { on: true, says: "another", path: "C:\\Users\\Me\\Downloads\\gopeed-custom-new\\gopeed.exe" };
    for (const [name, is, viewport, zoom] of [
      ["on", on], ["off", {}], ["stopped", { says: "stopped" }], ["stopped-on", { ...on, says: "stopped" }],
      ["missing", { says: "missing", path: null }], ["missing-on", { ...on, says: "missing", path: null }],
      ["closed", { ...on, says: "closed" }], ["another", other],
      ["missing-narrow", { says: "missing", path: null }, narrow], ["another-narrow", other, narrow],
      ["another-large", other, { width: 780, height: 500 }, 2],
    ]) {
      const page = await open(browser, "index.html", { scheme, viewport: viewport || { width: 780, height: 600 }, scale: 1.5,
        config: { phones: { rule: true, phones: [{}], screen: true, down: is } } });
      await go(page);
      await page.evaluate((zoom) => {
        if (zoom) document.body.style.zoom = zoom;
        document.getElementById("ph-down").scrollIntoView({ block: "end" });
      }, zoom || 0);
      await page.mouse.move(1, 1);
      await page.screenshot({ path: path.join(OUT, scheme, "pc-downloads-" + name + ".png") });
      if (page.problems.length) {
        failed += 1;
        console.log(page.problems.join("\n"));
      }
      await page.context().close();
    }
  }
  // Each state of the gamepad's driver, where the page shows it.
  for (const scheme of ["dark", "black", "light"]) {
    for (const [driver, viewport] of [
      ...Object.keys(PAD).map((d) => [d, { width: 780, height: 500 }]), ["missing", { width: 680, height: 440 }],
    ]) {
      const page = await open(browser, "index.html", { config: { phones: { rule: true, phones: [{}], driver } }, scheme,
        viewport, scale: 1.5 });
      await go(page);
      await page.evaluate(() => {
        document.getElementById("ph-pad").scrollIntoView({ block: "center" });
      });
      await page.mouse.move(1, 1);
      const name = "pc-gamepad-" + driver + (viewport.width < 780 ? "-narrow" : "");
      await page.screenshot({ path: path.join(OUT, scheme, name + ".png") });
      await page.context().close();
    }
  }
  for (const scheme of ["dark", "black", "light"]) {
    const page = await open(browser, "index.html", { config: { phones: { rule: true } }, scheme, scale: 1.5,
      viewport: { width: 780, height: 600 } });
    await asked(page, "Galaxy S23 Ultra");
    await page.screenshot({ path: path.join(OUT, scheme, "pc-phones-allow.png") });
    await click(page, "#ph-deny");
    await page.evaluate(() => window.__phones.ask("Galaxy S23 Ultra", true));
    await settle(page);
    await page.screenshot({ path: path.join(OUT, scheme, "pc-phones-allow-waits.png") });
    await page.evaluate(() => window.__phones.waited());
    await settle(page);
    await page.screenshot({ path: path.join(OUT, scheme, "pc-phones-allow-waited.png") });
    await page.context().close();
  }
  // Several devices: the list, and each window over it.
  const id = (n) => String(n).repeat(64);
  const LONG = "Workshop computer upstairs tablet two";
  for (const scheme of ["dark", "black", "light"]) {
    const TWO = [{ id: id(1), name: "Phone", battery: 80 }, { id: id(2), name: "Phone 2", own: "Phone", connected: false }];
    for (const [name, phones, act, viewport] of [
      ["phones-one", [{ id: id(1), name: "Phone", battery: 80 }], null],
      ["phones-one-renamed", [{ id: id(1), name: "Kitchen", own: "Phone" }], null],
      ["phones-two-same-name", TWO, null],
      ["phones-two-long", [TWO[0], { id: id(2), name: LONG, battery: 7 }], null],
      ["phones-two-narrow", [TWO[0], { id: id(2), name: LONG, battery: 7 }], null, { width: 680, height: 440 }],
      ["phones-eight", Array.from({ length: 8 }, (_, i) => (
        { id: id(i), name: i === 3 ? LONG : "Device " + (i + 1), connected: i % 3 === 0, battery: i ? 40 + i : null })), null,
        { width: 780, height: 1040 }],
      ["phones-rename", TWO, (page) => page.locator(".ph-rename").nth(1).click()],
      ["phones-rename-taken", TWO, async (page) => {
        await page.locator(".ph-rename").nth(1).click();
        await page.fill("#ph-name", "Phone");
        await page.keyboard.press("Enter");
      }],
      ["phones-remove", [TWO[0], { id: id(2), name: LONG }], (page) => page.locator(".ph-remove").nth(1).click()],
      ["phones-added-with", [{ ...TWO[0], added: ["Tablet"] }, { ...TWO[1], added_with: "Phone" }], null],
      ["phones-remove-with-added", [{ ...TWO[0], added: ["Tablet"] }, { ...TWO[1], added_with: "Phone" }],
        (page) => page.locator(".ph-remove").first().click()],
      ["phones-remove-with-long-names",
        [{ ...TWO[0], added: ["Tablet", LONG, "Laptop"] }, { ...TWO[1], added_with: LONG }],
        (page) => page.locator(".ph-remove").first().click()],
      ["phones-ask-same-name", [TWO[0]], (page) => page.evaluate(() => window.__phones.ask("Phone", false, "Phone 2"))],
    ]) {
      const page = await open(browser, "index.html", { config: { phones: { rule: true, phones } }, scheme,
        viewport: viewport || { width: 780, height: 600 }, scale: 1.5 });
      await go(page);
      if (act) await act(page);
      await settle(page);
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
