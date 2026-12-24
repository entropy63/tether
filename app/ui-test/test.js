// Behaviour of the popup and the settings pages: node app/ui-test/test.js
"use strict";
const assert = require("assert/strict");
const { open, launch } = require("./harness");

const tests = [];
const test = (name, file, options, run) => tests.push({ name, file, options, run });

const calls = (page, cmd) => page.evaluate((c) => window.__mock.named(c).map((x) => x.args), cmd);
const last = async (page, cmd) => (await calls(page, cmd)).at(-1);
const count = async (page, cmd) => (await calls(page, cmd)).length;
const clear = (page) => page.evaluate(() => { window.__mock.calls.length = 0; });
const ids = (page) => page.$$eval(".row", (r) => r.map((x) => x.dataset.id));
const focused = (page) => page.$$eval(".row.focus", (r) => r.map((x) => x.dataset.id));
const titles = (page) => page.$$eval(".row .tt", (r) => r.map((x) => x.textContent));
const badges = (page) => page.$$eval(".row .n", (r) => r.map((x) => x.textContent));
const visible = (page, sel) => page.locator(sel).isVisible();
const settle = (page) => page.evaluate(() => new Promise((r) => setTimeout(r, 30)));
const emit = async (page, name) => {
  await page.evaluate((n) => window.__mock.emit(n, {}), name);
  await settle(page);
};
const row = (page, n) => page.locator(".row").nth(n);
async function press(page, ...keys) {
  for (const k of keys) await page.keyboard.press(k);
  await settle(page);
}
async function type(page, text) {
  await page.keyboard.type(text);
  await settle(page);
}

/* ---------- popup: opening and keys ---------- */

test("first load asks for one page and says it is ready once", "popup.html", {}, async (page) => {
  assert.deepEqual(await last(page, "clip_list"), { tab: "history", query: "", offset: 0, limit: 40 });
  await page.waitForTimeout(200);
  assert.equal(await count(page, "popup_ready"), 1);
  assert.equal(await page.evaluate(() => document.activeElement.id), "q");
  assert.equal((await ids(page)).length, 6);
  assert.deepEqual(await focused(page), []);
  assert.ok(await visible(page, "#hint-mouse"));
  assert.equal(await page.getAttribute("#q", "autocomplete"), "off");
  assert.equal(await page.getAttribute("#q", "spellcheck"), "false");
});

test("popup-open resets search, tab, ticks and scroll, then says ready once", "popup.html",
  { config: { scenario: "big" } }, async (page) => {
    await press(page, "Space");
    await type(page, "number 1");
    await page.click("#tab-saved");
    await page.click("#tab-history");
    await settle(page);
    await page.$eval("#list", (l) => { l.scrollTop = 500; });
    await clear(page);
    await emit(page, "popup-open");
    await page.waitForTimeout(200);
    assert.equal(await page.inputValue("#q"), "");
    assert.equal(await page.getAttribute("#tab-history", "aria-selected"), "true");
    assert.equal(await page.$$eval(".row.sel", (r) => r.length), 0);
    assert.equal(await page.$eval("#list", (l) => l.scrollTop), 0);
    assert.deepEqual(await calls(page, "clip_list"), [{ tab: "history", query: "", offset: 0, limit: 40 }]);
    assert.equal(await count(page, "popup_ready"), 1);
    assert.equal(await page.evaluate(() => document.activeElement.id), "q");
  });

test("Enter pastes the top row, arrows move, Enter pastes the focused one", "popup.html", {}, async (page) => {
  const all = await ids(page);
  await press(page, "Enter");
  assert.deepEqual(await last(page, "clip_paste"), { ids: [all[0]], plain: false });
  await press(page, "ArrowDown");
  assert.deepEqual(await focused(page), [all[0]]);
  assert.ok(await visible(page, "#hint-keys"));
  await press(page, "ArrowDown", "ArrowDown");
  assert.deepEqual(await focused(page), [all[2]]);
  await press(page, "ArrowUp");
  assert.deepEqual(await focused(page), [all[1]]);
  await press(page, "Enter");
  assert.deepEqual(await last(page, "clip_paste"), { ids: [all[1]], plain: false });
  await press(page, "Shift+Enter");
  assert.deepEqual(await last(page, "clip_paste"), { ids: [all[1]], plain: true });
  await press(page, "ArrowUp", "ArrowUp");
  assert.deepEqual(await focused(page), [all[0]], "stops at the top");
});

test("typing searches, marks the match and focuses the first result", "popup.html", {}, async (page) => {
  await type(page, "invoice");
  assert.equal((await last(page, "clip_list")).query, "invoice");
  assert.deepEqual(await titles(page), ["invoice-december.pdf"]);
  assert.equal(await page.textContent(".row mark"), "invoice");
  assert.deepEqual(await focused(page), await ids(page));
  await press(page, "Enter");
  assert.deepEqual((await last(page, "clip_paste")).ids, await ids(page));
});

test("Enter right after typing waits for the new results", "popup.html", {}, async (page) => {
  await page.evaluate(() => { window.__mock.delay = 80; });
  await page.keyboard.type("Meeting");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => window.__mock.named("clip_paste").length === 1);
  const wanted = await page.evaluate(() => window.__mock.history.find((x) => x.text.startsWith("Meeting")).id);
  assert.deepEqual((await last(page, "clip_paste")).ids, [wanted]);
});

test("Space ticks on an empty search and after arrows, but is a space while typing", "popup.html", {},
  async (page) => {
    const all = await ids(page);
    await press(page, "Space");
    assert.deepEqual(await badges(page), ["1", "", "", "", "", ""]);
    assert.equal(await page.inputValue("#q"), "");
    await press(page, "Space");
    assert.equal(await page.$$eval(".row.sel", (r) => r.length), 0);
    await type(page, "Meeting moved");
    assert.equal(await page.inputValue("#q"), "Meeting moved", "space inside a search");
    assert.equal(await page.$$eval(".row.sel", (r) => r.length), 0);
    await press(page, "ArrowDown", "Space");
    assert.equal(await page.inputValue("#q"), "Meeting moved");
    assert.equal(await page.$$eval(".row.sel", (r) => r.length), 1);
    assert.equal(all.length, 6);
  });

test("ticked rows are numbered in order and pasted together", "popup.html", {}, async (page) => {
  const all = await ids(page);
  await press(page, "ArrowDown", "ArrowDown", "ArrowDown", "Space"); // row 3
  await press(page, "ArrowUp", "ArrowUp", "Space"); // row 1
  assert.deepEqual(await badges(page), ["2", "", "1", "", "", ""]);
  assert.equal(await page.textContent("#paste"), "Paste 2 together");
  assert.ok(await visible(page, "#picked"));
  assert.ok(!(await visible(page, "#hint-keys")));
  assert.equal(await page.$$eval(".ck", (c) => c.filter((x) => x.offsetParent).length), 6, "all boxes show");
  await press(page, "Enter");
  assert.deepEqual(await last(page, "clip_paste"), { ids: [all[2], all[0]], plain: false });
  await page.click("#plain");
  assert.deepEqual(await last(page, "clip_paste"), { ids: [all[2], all[0]], plain: true });
  await page.click("#paste");
  assert.deepEqual(await last(page, "clip_paste"), { ids: [all[2], all[0]], plain: false });
  await row(page, 2).locator(".ck").click();
  assert.deepEqual(await badges(page), ["1", "", "", "", "", ""]);
  assert.equal(await page.textContent("#paste"), "Paste 1 item");
});

test("ticks survive a search and keep their order", "popup.html", {}, async (page) => {
  const all = await ids(page);
  await press(page, "Space");
  await type(page, "clip-0412");
  await press(page, "ArrowDown", "Space");
  await press(page, "Control+a", "Backspace");
  assert.deepEqual(await badges(page), ["1", "", "", "", "2", ""]);
  await press(page, "Enter");
  assert.deepEqual((await last(page, "clip_paste")).ids, [all[0], all[4]]);
});

test("Esc hides the popup", "popup.html", {}, async (page) => {
  await type(page, "abc");
  await press(page, "Escape");
  assert.equal(await count(page, "popup_hide"), 1);
});

test("Delete removes the focused row only", "popup.html", {}, async (page) => {
  const all = await ids(page);
  await press(page, "Delete");
  assert.equal(await count(page, "clip_remove"), 0, "nothing focused, nothing removed");
  await press(page, "ArrowDown", "ArrowDown", "Delete");
  assert.deepEqual(await last(page, "clip_remove"), { id: all[1], tab: "history" });
  assert.deepEqual(await ids(page), all.filter((x) => x !== all[1]));
  assert.deepEqual(await focused(page), [all[2]]);
});

test("Delete inside the search text edits the text", "popup.html", {}, async (page) => {
  await type(page, "invoicex");
  await press(page, "Backspace", "Home", "Delete");
  assert.equal(await page.inputValue("#q"), "nvoice");
  assert.equal(await count(page, "clip_remove"), 0);
  await press(page, "End", "Delete");
  assert.equal(await count(page, "clip_remove"), 1);
});

test("Tab and Ctrl+Tab switch between History and Saved", "popup.html", {}, async (page) => {
  await press(page, "Tab");
  assert.equal((await last(page, "clip_list")).tab, "saved");
  assert.equal(await page.getAttribute("#tab-saved", "aria-selected"), "true");
  assert.deepEqual(await titles(page), ["Home address", "Email signature", "IBAN", "Wi-Fi name"]);
  assert.ok(await visible(page, "#saved-note"));
  assert.ok(await visible(page, "#add-open"));
  await press(page, "Control+Tab");
  assert.equal((await last(page, "clip_list")).tab, "history");
  assert.equal(await page.evaluate(() => document.activeElement.id), "q");
  await press(page, "Shift+Tab");
  assert.equal(await page.getAttribute("#tab-saved", "aria-selected"), "true");
});

/* ---------- popup: mouse ---------- */

test("a click pastes the row and keeps the search box focused", "popup.html", {}, async (page) => {
  const all = await ids(page);
  await row(page, 3).click();
  assert.deepEqual(await last(page, "clip_paste"), { ids: [all[3]], plain: false });
  assert.equal(await page.evaluate(() => document.activeElement.id), "q");
});

test("tick box and Save text show on hover, and neither pastes", "popup.html", {}, async (page) => {
  const first = row(page, 0);
  await page.mouse.move(1, 1);
  assert.ok(!(await first.locator(".ck").isVisible()));
  assert.ok(!(await first.locator(".pin").isVisible()));
  await first.hover();
  assert.ok(await first.locator(".ck").isVisible());
  assert.ok(await first.locator(".pin").isVisible());
  await row(page, 3).hover();
  assert.equal(await row(page, 3).locator(".pin").count(), 0, "files cannot be saved as text");
  await first.hover();
  await first.locator(".pin").click();
  await settle(page);
  assert.deepEqual(await last(page, "clip_pin"), { id: (await ids(page))[0] });
  assert.equal(await row(page, 0).locator(".pin").count(), 0);
  await row(page, 5).hover();
  await row(page, 5).locator(".ck").click();
  assert.equal(await row(page, 5).locator(".n").textContent(), "1");
  assert.equal(await count(page, "clip_paste"), 0);
  assert.ok(await row(page, 1).locator(".ck").isVisible());
});

test("Save on a picture says where it went", "popup.html", {}, async (page) => {
  await row(page, 2).locator(".save").click();
  await settle(page);
  assert.deepEqual(await last(page, "clip_save_image"), { id: (await ids(page))[2] });
  assert.match(await page.textContent("#toast"), /^Saved to C:\\Users\\Ali\\Pictures/);
  assert.equal(await count(page, "clip_paste"), 0);
  assert.equal(await row(page, 3).locator(".save").count(), 0);
});

test("a hidden password shows for five seconds, then dots again", "popup.html", {}, async (page) => {
  const secret = "K7#mQ2-vLp9x";
  const html = () => page.$eval("#list", (l) => l.textContent);
  assert.ok(!(await html()).includes(secret));
  assert.equal(await row(page, 1).locator(".dots").count(), 1);
  await row(page, 1).locator(".show").click();
  await settle(page);
  assert.ok((await html()).includes(secret));
  assert.equal(await count(page, "clip_paste"), 0);
  await page.waitForTimeout(4500);
  assert.ok((await html()).includes(secret), "still there after 4.5 s");
  await page.waitForTimeout(800);
  assert.ok(!(await html()).includes(secret));
  assert.equal(await row(page, 1).locator(".dots").count(), 1);
});

test("a shown password is hidden again on Esc, on leaving and on reopening", "popup.html", {}, async (page) => {
  const shown = () => page.$eval("#list", (l) => l.textContent.includes("K7#mQ2"));
  for (const leave of [
    () => press(page, "Escape"),
    () => page.evaluate(() => window.dispatchEvent(new Event("blur"))),
    () => emit(page, "popup-open"),
  ]) {
    await row(page, 1).locator(".show").click();
    await settle(page);
    assert.ok(await shown());
    await leave();
    assert.ok(!(await shown()));
  }
});

test("with dots switched off the password is shown and flagged", "popup.html", { config: { mask: false } },
  async (page) => {
    assert.equal(await row(page, 1).locator(".tt").textContent(), "K7#mQ2-vLp9x");
    assert.equal(await row(page, 1).locator(".tag").textContent(), "Password");
    assert.equal(await row(page, 1).locator(".show").count(), 0);
  });

test("copied text is never read as HTML", "popup.html",
  { config: { history: [{ text: "<img src=x onerror=alert(1)><b>bold</b>" }] } }, async (page) => {
    assert.equal(await page.$$eval("#list img, #list b:not(.sprite b)", (x) => x.length), 0);
    assert.equal((await titles(page))[0], "<img src=x onerror=alert(1)><b>bold</b>");
    await type(page, "bold");
    assert.equal(await page.textContent(".row mark"), "bold");
  });

test("a failed paste says why", "popup.html", {}, async (page) => {
  await page.evaluate(() => { window.__mock.fail.clip_paste = "That window did not accept the paste."; });
  await press(page, "Enter");
  assert.equal(await page.textContent("#toast"), "That window did not accept the paste.");
  await press(page, "Enter");
  assert.equal(await count(page, "clip_paste"), 2, "can try again");
});

test("a reload does not disturb a search on its way or a shown password", "popup.html", {}, async (page) => {
  await page.evaluate(() => { window.__mock.delay = 80; });
  await page.keyboard.type("invoice");
  await page.evaluate(() => window.__mock.emit("history-changed", {}));
  await page.waitForTimeout(250);
  assert.deepEqual(await titles(page), ["invoice-december.pdf"]);
  assert.deepEqual(await focused(page), await ids(page));
  await page.evaluate(() => { window.__mock.delay = 0; });
  await press(page, "Control+a", "Backspace");
  await row(page, 1).locator(".show").click();
  await emit(page, "history-changed");
  assert.equal(await row(page, 1).locator(".tt").textContent(), "K7#mQ2-vLp9x");
});

/* ---------- popup: saved texts ---------- */

test("Save a text: Esc only closes the form, saving sends title and text", "popup.html", {}, async (page) => {
  await press(page, "Tab");
  await page.click("#add-open");
  assert.equal(await page.evaluate(() => document.activeElement.id), "add-title");
  assert.ok(await page.isDisabled("#add-save"));
  await press(page, "Escape");
  assert.equal(await count(page, "popup_hide"), 0);
  assert.ok(!(await visible(page, "#add")));
  await page.click("#add-open");
  await type(page, "Gate code");
  await press(page, "Tab");
  assert.equal(await page.evaluate(() => document.activeElement.id), "add-text");
  await type(page, "4471 # then");
  await press(page, "Enter");
  await type(page, "star");
  await press(page, "Control+Enter");
  assert.deepEqual(await last(page, "clip_add_saved"), { title: "Gate code", text: "4471 # then\nstar" });
  assert.ok(!(await visible(page, "#add")));
  assert.equal((await titles(page))[0], "Gate code");
  await press(page, "ArrowDown", "Delete");
  assert.equal((await last(page, "clip_remove")).tab, "saved");
  await press(page, "Space");
  assert.ok(await visible(page, "#picked"));
  assert.ok(await visible(page, "#add-open"), "can still add while something is ticked");
});

/* ---------- popup: paging, changes, states ---------- */

test("5,000 items: a page of 40, more on scroll and past the last row", "popup.html",
  { config: { scenario: "big" } }, async (page) => {
    assert.equal((await ids(page)).length, 40);
    await clear(page);
    await page.$eval("#list", (l) => { l.scrollTop = l.scrollHeight; });
    await page.waitForFunction(() => document.querySelectorAll(".row").length === 80);
    assert.deepEqual(await calls(page, "clip_list"), [{ tab: "history", query: "", offset: 40, limit: 40 }]);
    await emit(page, "popup-open");
    assert.equal((await ids(page)).length, 40);
    for (let i = 0; i < 45; i++) await page.keyboard.press("ArrowDown");
    await settle(page);
    assert.equal((await ids(page)).length, 80);
    assert.deepEqual(await focused(page), [(await ids(page))[44]]);
    const inView = await page.$eval(".row.focus", (r) => {
      const a = r.getBoundingClientRect();
      const b = document.getElementById("list").getBoundingClientRect();
      return a.top >= b.top - 1 && a.bottom <= b.bottom + 1;
    });
    assert.ok(inView);
  });

test("history-changed reloads and stays where the person is", "popup.html",
  { config: { scenario: "big" } }, async (page) => {
    for (let i = 0; i < 12; i++) await page.keyboard.press("ArrowDown");
    await settle(page);
    const before = await focused(page);
    const top = () => page.$eval(".row.focus", (r) => r.getBoundingClientRect().top);
    const y = await top();
    await page.evaluate(() => window.__mock.add({ text: "A brand new copy" }));
    await clear(page);
    await emit(page, "history-changed");
    assert.deepEqual(await focused(page), before);
    assert.ok(Math.abs((await top()) - y) < 1.5, "row did not move");
    assert.equal((await titles(page))[0], "A brand new copy");
    assert.equal((await calls(page, "clip_list")).length, 1);
    await page.$eval("#list", (l) => { l.scrollTop = 0; });
    await page.evaluate(() => window.__mock.add({ text: "Newer still" }));
    await emit(page, "history-changed");
    assert.equal(await page.$eval("#list", (l) => l.scrollTop), 0);
    assert.equal((await titles(page))[0], "Newer still");
    await clear(page);
    await page.evaluate(() => Object.defineProperty(document, "hidden", { value: true, configurable: true }));
    await emit(page, "history-changed");
    assert.equal(await count(page, "clip_list"), 0, "not while hidden");
  });

test("empty states use plain words", "popup.html", { config: { scenario: "empty" } }, async (page) => {
  assert.equal(await page.textContent("#empty-title"), "Nothing copied yet");
  assert.ok(!(await visible(page, "#hint-mouse")));
  await press(page, "Enter", "ArrowDown", "Space", "Delete");
  assert.equal(await count(page, "clip_paste"), 0);
  await type(page, "zzz");
  assert.equal(await page.textContent("#empty-title"), "No matches");
  assert.match(await page.textContent("#empty-text"), /zzz/);
  await press(page, "Control+a", "Backspace", "Tab");
  assert.equal(await page.textContent("#empty-title"), "No saved texts");
  assert.ok(await visible(page, "#add-open"));
});

test("locked: says so and can start a new history", "popup.html", { config: { scenario: "locked" } },
  async (page) => {
    assert.equal(await page.textContent("#empty-title"), "Your history is locked");
    assert.match(await page.textContent("#empty-text"), /keeps the old one aside/);
    assert.ok(!(await visible(page, "#searchbar")));
    assert.ok(!(await visible(page, "#tabs")));
    await press(page, "Enter");
    assert.equal(await count(page, "clip_start_fresh"), 0, "a stray Enter does nothing");
    await press(page, "Escape");
    assert.equal(await count(page, "popup_hide"), 1);
    await page.click("#fresh");
    await settle(page);
    assert.equal(await count(page, "clip_start_fresh"), 1);
    assert.equal(await page.textContent("#empty-title"), "Nothing copied yet");
    assert.ok(await visible(page, "#searchbar"));
  });

test("damaged: a banner, and the rows that read", "popup.html", { config: { problem: "damaged" } },
  async (page) => {
    assert.match(await page.textContent("#banner"), /copied aside/);
    assert.equal((await ids(page)).length, 6);
  });

test("failed: says so", "popup.html", {}, async (page) => {
  await page.evaluate(() => { window.__mock.fail.clip_list = "boom"; });
  await emit(page, "popup-open");
  assert.equal(await page.textContent("#empty-title"), "The history cannot be opened");
});

/* ---------- settings ---------- */

test("Clipboard is the first and default page", "index.html", {}, async (page) => {
  assert.deepEqual(await page.$$eval(".side button", (b) => b.map((x) => x.textContent.trim())),
    ["Clipboard", "Audio", "Phones", "Shortcuts", "General"]);
  assert.ok(await visible(page, "#page-clipboard"));
  assert.ok(!(await visible(page, "#page-audio")));
  assert.equal(await page.inputValue("#max"), "2");
  assert.equal(await page.inputValue("#unit"), "gb");
  assert.equal(await page.inputValue("#text-days"), "30");
  assert.equal(await page.textContent("#usage"), "128 items, 45 MB now.");
  assert.equal(await page.$$eval("text=Sync", (x) => x.length), 0);
});

test("clipboard options are sent by name", "index.html", {}, async (page) => {
  await page.click("#mask");
  assert.deepEqual(await last(page, "set_clipboard_option"), { name: "mask_private", value: false });
  assert.equal(await page.getAttribute("#mask", "aria-checked"), "false");
  for (const [id, name] of [["text-days", "text_days"], ["photo-days", "photo_days"],
    ["video-days", "video_days"], ["file-days", "file_days"]]) {
    await page.selectOption("#" + id, "0");
    assert.deepEqual(await last(page, "set_clipboard_option"), { name, value: 0 });
  }
  assert.equal(await page.$eval("#text-days", (s) => s.selectedOptions[0].textContent), "Never");
});

test("size limit: number, unit, no limit and bad input", "index.html", {}, async (page) => {
  const sent = () => last(page, "set_clipboard_option");
  await page.fill("#max", "3");
  await page.press("#max", "Enter");
  assert.deepEqual(await sent(), { name: "max_mb", value: 3072 });
  await page.fill("#max", "1.5");
  await page.press("#max", "Enter");
  assert.deepEqual(await sent(), { name: "max_mb", value: 1536 });
  assert.equal(await page.inputValue("#max"), "1.5");
  await page.selectOption("#unit", "mb");
  assert.equal(await page.inputValue("#max"), "1536");
  await page.evaluate(() => window.__mock.emit("state", window.__mock.state()));
  assert.equal(await page.inputValue("#unit"), "mb", "the picked unit stays");
  await page.fill("#max", "500");
  await page.press("#max", "Enter");
  assert.deepEqual(await sent(), { name: "max_mb", value: 500 });
  await clear(page);
  for (const bad of ["", "abc", "-4", "0"]) {
    await page.fill("#max", bad);
    await page.press("#max", "Enter");
    assert.equal(await page.inputValue("#max"), "500");
  }
  assert.equal(await count(page, "set_clipboard_option"), 0);
  await page.selectOption("#unit", "none");
  assert.deepEqual(await sent(), { name: "max_mb", value: 0 });
  assert.ok(!(await visible(page, "#max")));
  await page.selectOption("#unit", "gb");
  assert.deepEqual(await sent(), { name: "max_mb", value: 2048 });
});

test("a half-typed number is not overwritten by a state event", "index.html", {}, async (page) => {
  await page.fill("#max", "7");
  await page.evaluate(() => window.__mock.emit("state", window.__mock.state()));
  assert.equal(await page.inputValue("#max"), "7");
});

test("Change records the next combination", "index.html", {}, async (page) => {
  await page.click('[data-page="shortcuts"]');
  const caps = () => page.$$eval("#combo .key", (k) => k.map((x) => x.textContent));
  assert.deepEqual(await caps(), ["Win", "Alt", "V"]);
  await page.click("#change");
  assert.equal(await page.textContent("#combo"), "Press the new keys");
  await press(page, "k");
  assert.equal(await count(page, "set_shortcut"), 0, "a letter alone is not enough");
  await press(page, "Shift+K");
  assert.equal(await count(page, "set_shortcut"), 0);
  await press(page, "Control+Space");
  assert.equal(await count(page, "set_shortcut"), 0);
  await press(page, "Control+Alt+k");
  assert.deepEqual(await last(page, "set_shortcut"),
    { shortcut: { win: false, ctrl: true, alt: true, shift: false, key: 75 } });
  assert.deepEqual(await caps(), ["Ctrl", "Alt", "K"]);
  assert.equal(await page.textContent("#change"), "Change");

  await page.click("#change");
  await page.keyboard.down("Meta");
  await page.keyboard.down("Shift");
  await page.keyboard.press("F9");
  await page.keyboard.up("Shift");
  await page.keyboard.up("Meta");
  await settle(page);
  assert.deepEqual(await last(page, "set_shortcut"),
    { shortcut: { win: true, ctrl: false, alt: false, shift: true, key: 120 } });

  await page.click("#change");
  await press(page, "Alt+Digit4");
  assert.equal((await last(page, "set_shortcut")).shortcut.key, 52);

  await clear(page);
  await page.click("#change");
  await press(page, "Escape");
  assert.equal(await page.textContent("#change"), "Change");
  assert.deepEqual(await caps(), ["Alt", "4"]);
  await page.click("#change");
  await page.click("#change"); // the button reads Cancel while recording
  await press(page, "Control+j");
  assert.equal(await count(page, "set_shortcut"), 0);
});

test("a taken shortcut shows the reason and keeps the old one", "index.html", {}, async (page) => {
  await page.click('[data-page="shortcuts"]');
  await page.evaluate(() => { window.__mock.fail.set_shortcut = "Another program uses that."; });
  await page.click("#change");
  await press(page, "Control+Alt+k");
  assert.equal(await page.textContent("#error"), "Another program uses that.");
  assert.deepEqual(await page.$$eval("#combo .key", (k) => k.map((x) => x.textContent)), ["Win", "Alt", "V"]);
});

test("Use Win+V asks first: cancel, later, restart now", "index.html", {}, async (page) => {
  await page.click('[data-page="shortcuts"]');
  await page.click("#winv");
  assert.ok(await visible(page, "#confirm"));
  assert.match(await page.textContent("#confirm-text"), /closes open folder windows, and the taskbar blinks/);
  assert.equal(await page.evaluate(() => document.activeElement.id), "confirm-cancel");
  for (let i = 0; i < 4; i++) {
    await page.keyboard.press("Tab");
    assert.ok(await page.evaluate(() => !!document.activeElement.closest("#confirm")));
  }
  await press(page, "Escape");
  assert.ok(!(await visible(page, "#confirm")));
  await page.click("#winv");
  await page.click("#confirm-cancel");
  assert.equal(await count(page, "set_win_v"), 0);

  await page.click("#winv");
  await page.click("#confirm-later");
  await settle(page);
  assert.deepEqual(await last(page, "set_win_v"), { on: true });
  assert.equal(await count(page, "restart_explorer"), 0);
  assert.equal(await page.getAttribute("#winv", "aria-checked"), "true");
  assert.ok(await visible(page, "#winv-waiting"));
  assert.ok(await visible(page, "#change"), "the other shortcut can still be changed");

  await page.click("#restart");
  assert.ok(!(await visible(page, "#confirm-later")));
  await page.click("#confirm-cancel");
  assert.equal(await count(page, "restart_explorer"), 0);
  await page.click("#restart");
  await page.click("#confirm-now");
  await settle(page);
  assert.equal(await count(page, "restart_explorer"), 1);
  assert.ok(!(await visible(page, "#winv-waiting")));
  assert.ok(!(await visible(page, "#change")), "no dead button while Win+V is in use");
  assert.deepEqual(await page.$$eval("#combo .key", (k) => k.map((x) => x.textContent)), ["Win", "V"]);

  await clear(page);
  await page.click("#winv");
  await page.click("#confirm-now");
  await settle(page);
  assert.deepEqual(await page.evaluate(() => window.__mock.calls.map((c) => c.cmd)),
    ["set_win_v", "restart_explorer"]);
  assert.deepEqual(await last(page, "set_win_v"), { on: false });
  assert.equal(await page.getAttribute("#winv", "aria-checked"), "false");
});

test("a failed Win+V change does not restart Explorer", "index.html", {}, async (page) => {
  await page.click('[data-page="shortcuts"]');
  await page.evaluate(() => { window.__mock.fail.set_win_v = "Windows did not let Tether change that."; });
  await page.click("#winv");
  await page.click("#confirm-now");
  await settle(page);
  assert.equal(await count(page, "restart_explorer"), 0);
  assert.equal(await page.textContent("#error"), "Windows did not let Tether change that.");
});

test("Audio and General still work", "index.html", {}, async (page) => {
  await page.click('[data-page="audio"]');
  await page.click("#paused");
  assert.deepEqual(await last(page, "set_option"), { name: "paused", value: true });
  await page.click('[data-page="general"]');
  assert.equal(await page.textContent("#version"), "0.2.0");
});

/* ---------- speed ---------- */

async function speed(browser) {
  const page = await open(browser, "popup.html", { config: { scenario: "big" } });
  const times = [];
  for (let i = 0; i < 10; i++) {
    await page.waitForTimeout(150);
    times.push(await page.evaluate(async () => {
      window.__mock.calls.length = 0;
      const start = performance.now();
      window.__mock.emit("popup-open", {});
      while (!window.__mock.named("popup_ready").length) await new Promise((r) => setTimeout(r, 1));
      return window.__mock.named("popup_ready")[0].at - start;
    }));
  }
  await page.context().close();
  times.sort((a, b) => a - b);
  return { median: times[5], worst: times[9] };
}

(async () => {
  const browser = await launch();
  let failed = 0;
  const only = process.argv[2];
  for (const t of tests) {
    if (only && !t.name.includes(only)) continue;
    let page;
    try {
      page = await open(browser, t.file, t.options);
      await t.run(page);
      assert.deepEqual(page.problems, []);
      console.log("ok    " + t.name);
    } catch (e) {
      failed += 1;
      console.log("FAIL  " + t.name + "\n" + (e.stack || e));
    }
    if (page) await page.context().close();
  }
  const { median, worst } = await speed(browser);
  const fast = worst < 150;
  if (!fast) failed += 1;
  console.log((fast ? "ok    " : "FAIL  ") + "5,000 items: popup-open to popup_ready, median " + median.toFixed(0) +
    " ms, worst " + worst.toFixed(0) + " ms (limit 150, the mock's list time not counted)");
  await browser.close();
  console.log(failed ? failed + " failed" : "all " + (tests.length + 1) + " passed");
  process.exit(failed ? 1 : 0);
})();
