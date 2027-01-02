// Behaviour of the popup and the settings pages: node app/ui-test/test.js
"use strict";
const assert = require("assert/strict");
const fs = require("fs");
const path = require("path");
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

test("each Enter is noted for the log, with counts only", "popup.html", {}, async (page) => {
  await page.waitForTimeout(200);
  assert.equal((await calls(page, "popup_ready")).length, 1);
  await press(page, "Enter");
  assert.deepEqual(await calls(page, "popup_enter"), [
    { items: 6, busy: false, repeat: false, alt: false, win: false },
  ]);
  assert.equal(await count(page, "clip_paste"), 1);
});

// Enter as the page hears it: `held` is how many times it says "still down".
const enter = async (page, held) => {
  await page.evaluate((times) => {
    const to = document.querySelector("#q");
    const send = (type, repeat) => to.dispatchEvent(new KeyboardEvent(type, { key: "Enter", repeat, bubbles: true }));
    for (let i = 0; i < times; i++) send("keydown", true);
    send("keyup", false);
  }, held);
  await settle(page);
};

test("a held Enter pastes once", "popup.html", {}, async (page) => {
  for (let i = 0; i < 4; i++) await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await settle(page);
  assert.equal(await count(page, "clip_paste"), 1);
});

test("Enter held since before the popup opened pastes nothing", "popup.html", {}, async (page) => {
  await enter(page, 5);
  assert.equal(await count(page, "clip_paste"), 0);
});

test("a new press the web view takes for a held key pastes when it is let go", "popup.html", {}, async (page) => {
  const all = await ids(page);
  await enter(page, 1);
  assert.deepEqual(await calls(page, "clip_paste"), [{ ids: [all[0]], plain: false }]);
});

test("every opening forgets the Enter before it, pasted or not", "popup.html", {}, async (page) => {
  await press(page, "Enter");
  await emit(page, "popup-open");
  await clear(page);
  await enter(page, 1);
  assert.equal(await count(page, "clip_paste"), 1, "after a paste");

  // Opened and closed again with the key still down: nothing was pasted.
  await emit(page, "popup-open");
  await clear(page);
  await enter(page, 3);
  assert.equal(await count(page, "clip_paste"), 0);
  await emit(page, "popup-open");
  await enter(page, 1);
  assert.equal(await count(page, "clip_paste"), 1, "after closing without a paste");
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
  assert.match(await page.textContent("#toast"), /^Saved to C:\\Users\\Sam\\Pictures/);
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

/* ---------- popup: sync with the phone ---------- */

const MIN = 60000;
const linked = { on: true, paired: true, connected: true };
const phoneRows = () => [
  { text: "From this PC", copied_ms: Date.now() - 2 * MIN },
  { text: "From the phone", from_phone: true, copied_ms: Date.now() - 2 * MIN },
  { kind: "file", text: "invoice-december.pdf", file_count: 1, file_bytes: 219136, from_phone: true, away: true,
    copied_ms: Date.now() - 2 * MIN },
  { kind: "photo", width: 800, height: 600, size: 1258291, from_phone: true, away: true,
    thumb: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
    copied_ms: Date.now() - 2 * MIN },
];
const synced = { config: { sync: linked, history: phoneRows() } };
const metas = (page) => page.$$eval(".row .m", (r) => r.map((x) => x.textContent));
// Change what the phone has told the PC about one item, then say so.
async function change(page, n, patch) {
  const id = (await ids(page))[n];
  await page.evaluate(([i, p]) => Object.assign(window.__mock.find(i), p), [id, patch]);
  await emit(page, "history-changed");
  return id;
}

test("connected: the chip, and where each row came from", "popup.html", synced, async (page) => {
  assert.ok(await visible(page, "#chip"));
  assert.equal(await page.textContent("#chip"), "Galaxy S23 Ultra connected");
  assert.equal(await page.getAttribute("#chip-dot", "class"), "dot ok");
  assert.ok(!(await visible(page, "#syncoff")));
  assert.deepEqual(await metas(page), ["PC \u00b7 2 min ago", "Phone \u00b7 2 min ago",
    "On phone \u00b7 214 KB", "On phone \u00b7 1.2 MB"]);
  await press(page, "Tab");
  assert.equal(await page.textContent("#chip"), "Galaxy S23 Ultra connected");
  assert.equal((await metas(page))[0], "Flat 12, Al Olaya Street, Riyadh", "a named text shows the text");
  await page.click("#tab-history");
  await settle(page);
  assert.equal((await ids(page)).length, 4, "the chip is not a tab");
});

test("the chip names the one device that is there, and counts more of them", "popup.html", synced, async (page) => {
  const chip = async (...names) => {
    await page.evaluate((n) => { window.__mock.phone.names = n; }, names);
    await emit(page, "history-changed");
    const fits = await page.$eval("#chip-text", (e) => e.scrollWidth <= e.clientWidth);
    const inside = await page.$eval("#tabs", (e) => e.scrollWidth <= e.clientWidth);
    assert.ok(fits && inside, "all of it is on the page: " + names);
    return page.textContent("#chip");
  };
  assert.equal(await chip("Galaxy Tab"), "Galaxy Tab connected");
  assert.equal(await page.getAttribute("#chip", "title"), null, "nothing was left out");
  assert.equal(await chip("Galaxy Tab", "Galaxy S23 Ultra"), "2 devices connected");
  assert.equal(await chip("a", "b", "c"), "3 devices connected");
  const long = "Samsung Galaxy Tab S8+ of the living room upstairs";
  const short = await chip(long);
  assert.match(short, /^Samsung .*\u2026.*upstairs connected$/, short);
  assert.equal(await page.getAttribute("#chip", "title"), long + " connected");
  assert.match(await chip("\u{1F4F1}".repeat(40)), /^(\u{1F4F1})+\u2026(\u{1F4F1})+ connected$/u, "no half letters");
  assert.equal(await chip("Galaxy Tab"), "Galaxy Tab connected");
  assert.equal(await page.getAttribute("#chip", "title"), null);
});

test("a long name is made to fit again once the letters of the app are there", "popup.html",
  { config: { sync: { ...linked, names: ["Samsung Galaxy Tab S8+ of the living room upstairs"] } } }, async (page) => {
    await settle(page);
    assert.ok(await page.$eval("#chip-text", (e) => e.scrollWidth <= e.clientWidth));
    assert.match(await page.textContent("#chip"), /^Samsung .*\u2026.* connected$/);
  });

test("with several devices a row names the one it came from", "popup.html", { config: { sync: linked, history: [
  { text: "From the tablet", from_phone: true, from: "Tab S8", copied_ms: Date.now() - 2 * MIN },
  { text: "From before the update", from_phone: true, copied_ms: Date.now() - 2 * MIN },
  { text: "From here", copied_ms: Date.now() - 2 * MIN },
] } }, async (page) => {
  assert.deepEqual(await metas(page), ["Tab S8 \u00b7 2 min ago", "Phone \u00b7 2 min ago", "PC \u00b7 2 min ago"]);
});

test("paired but away, or nothing paired: no chip and no banner", "popup.html", synced, async (page) => {
  await page.evaluate(() => { window.__mock.phone.connected = false; });
  await emit(page, "history-changed");
  assert.ok(!(await visible(page, "#chip")));
  assert.ok(!(await visible(page, "#syncoff")));
  assert.equal((await metas(page))[0], "PC \u00b7 2 min ago");
  await page.evaluate(() => { window.__mock.phone.paired = false; });
  await emit(page, "history-changed");
  assert.ok(!(await visible(page, "#chip")));
  assert.ok(!(await visible(page, "#syncoff")));
  assert.deepEqual((await metas(page)).slice(0, 2), ["2 min ago", "Phone \u00b7 2 min ago"],
    "without a phone only rows that came from one name it");
  await page.evaluate(() => Object.assign(window.__mock.phone, { paired: true, connected: true }));
  await emit(page, "history-changed");
  assert.equal(await page.textContent("#chip"), "Galaxy S23 Ultra connected", "the phone came back");
});

test("sync off: chip, banner and Turn on", "popup.html",
  { config: { sync: { on: false, paired: true, connected: false }, history: phoneRows() } }, async (page) => {
    assert.equal(await page.textContent("#chip"), "Sync off");
    assert.equal(await page.getAttribute("#chip-dot", "class"), "dot warn");
    assert.ok(await visible(page, "#syncoff"));
    assert.equal(await page.textContent("#syncoff span"), "Sync is off. Copies stay on this PC.");
    await page.evaluate(() => { window.__mock.fail.set_clipboard_option = "Could not save the setting."; });
    await page.click("#sync-on");
    await settle(page);
    assert.equal(await page.textContent("#toast"), "Could not save the setting.");
    assert.ok(await visible(page, "#syncoff"));
    await page.evaluate(() => { delete window.__mock.fail.set_clipboard_option; });
    await clear(page);
    await page.click("#sync-on");
    await settle(page);
    assert.deepEqual(await calls(page, "set_clipboard_option"), [{ name: "sync", value: true }]);
    assert.equal(await count(page, "clip_list"), 1);
    assert.equal(await count(page, "clip_paste"), 0);
    assert.ok(!(await visible(page, "#syncoff")));
    assert.ok(!(await visible(page, "#chip")), "on, and not connected yet");
    assert.equal(await page.evaluate(() => document.activeElement.id), "q");
  });

test("sync off stays out of the way of the form and the locked state", "popup.html",
  { config: { sync: { on: false }, scenario: "locked" } }, async (page) => {
    assert.ok(!(await visible(page, "#syncoff")));
    assert.ok(!(await visible(page, "#chip")));
    await page.click("#fresh");
    await settle(page);
    assert.ok(await visible(page, "#syncoff"), "an empty history still says it");
    await press(page, "Tab");
    await page.click("#add-open");
    assert.ok(!(await visible(page, "#syncoff")));
  });

test("an item on the phone: Transfer, and nothing that needs the content", "popup.html",
  { config: { sync: linked, history: [
    ...phoneRows(),
    { text: "K7#mQ2-vLp9x", private: true, away: true, from_phone: true },
    { text: "A long note", away: true, from_phone: true, size: 2048 },
    { kind: "file", text: "a.pdf, b.pdf", file_count: 2, file_bytes: 3072, away: true, from_phone: true },
  ] } }, async (page) => {
    assert.equal(await row(page, 2).locator(".btn").textContent(), "Transfer");
    assert.equal(await row(page, 3).locator(".thumb").count(), 1, "a picture keeps its thumbnail");
    for (const n of [2, 3, 4, 5, 6]) {
      assert.equal(await row(page, n).locator(".btn").count(), 1);
      assert.equal(await row(page, n).locator(".get").count(), 1);
    }
    assert.equal((await metas(page))[5], "On phone \u00b7 2 KB");
    assert.equal((await metas(page))[6], "On phone \u00b7 2 files \u00b7 3 KB");
    await row(page, 5).hover();
    assert.ok(!(await row(page, 5).locator(".pin").count()), "cannot keep a text that is not here");
  });

test("Enter, a click and Transfer start the transfer instead of pasting", "popup.html", synced, async (page) => {
  const all = await ids(page);
  await row(page, 2).locator(".get").click();
  await settle(page);
  assert.deepEqual(await calls(page, "clip_transfer"), [{ id: all[2] }]);
  assert.equal((await metas(page))[2], "Waiting for phone\u2026");
  await row(page, 2).click();
  await press(page, "ArrowDown", "ArrowDown", "ArrowDown", "Enter");
  assert.equal(await count(page, "clip_transfer"), 1, "already on its way");
  await row(page, 3).click();
  await settle(page);
  assert.deepEqual(await last(page, "clip_transfer"), { id: all[3] });
  await change(page, 3, { transfer: null });
  await clear(page);
  await press(page, "ArrowDown", "Enter");
  assert.deepEqual(await focused(page), [all[3]]);
  assert.deepEqual(await calls(page, "clip_transfer"), [{ id: all[3] }]);
  await change(page, 3, { transfer: null });
  await press(page, "Shift+Enter");
  assert.equal(await count(page, "clip_transfer"), 2);
  assert.equal(await count(page, "clip_paste"), 0);
  await change(page, 3, { away: false, transfer: null });
  await press(page, "Enter");
  assert.deepEqual(await last(page, "clip_paste"), { ids: [all[3]], plain: false }, "pastes once it is here");
});

test("waiting, moving, failed: the words, the bar, Cancel and Try again", "popup.html", synced, async (page) => {
  const line = () => row(page, 2).locator(".m").textContent();
  const id = await change(page, 2, { transfer: { state: "waiting", done: 0, total: 219136 } });
  assert.equal(await line(), "Waiting for phone\u2026");
  assert.equal(await row(page, 2).locator(".btn").textContent(), "Cancel");
  assert.ok(!(await row(page, 2).locator(".prog").isVisible()));
  const cancel = await row(page, 2).locator(".cancel").elementHandle();
  const height = () => row(page, 2).evaluate((r) => r.getBoundingClientRect().height);
  const h = await height();

  await change(page, 2, { transfer: { state: "moving", done: 87655, total: 219136 } });
  assert.equal(await line(), "Transferring 40%");
  assert.ok(await row(page, 2).locator(".prog").isVisible());
  assert.equal(await row(page, 2).locator(".prog i").evaluate((i) => i.style.width), "40%");
  assert.ok(await cancel.evaluate((b) => b.isConnected), "the button under the mouse stays the same one");
  assert.equal(await height(), h, "the bar takes no room");
  await change(page, 2, { transfer: { state: "moving", done: 219136, total: 219136 } });
  assert.equal(await line(), "Transferring 100%");
  await change(page, 2, { transfer: { state: "moving", done: 0, total: 0 } });
  assert.equal(await line(), "Transferring 0%");

  await cancel.click();
  await settle(page);
  assert.deepEqual(await calls(page, "clip_cancel_transfer"), [{ id }]);
  assert.equal(await row(page, 2).locator(".btn").textContent(), "Transfer");
  assert.equal(await line(), "On phone \u00b7 214 KB");

  await change(page, 2, { transfer: { state: "failed", done: 5, total: 219136 } });
  assert.equal(await line(), "Transfer failed");
  assert.equal(await row(page, 2).locator(".btn").textContent(), "Try again");
  assert.equal(await row(page, 2).locator(".prog").count(), 0);
  await row(page, 2).locator(".retry").click();
  await settle(page);
  assert.deepEqual(await last(page, "clip_transfer"), { id });
  assert.equal(await line(), "Waiting for phone\u2026");
  await change(page, 2, { transfer: { state: "failed", done: 0, total: 1 } });
  await row(page, 2).click();
  await settle(page);
  assert.equal(await count(page, "clip_transfer"), 2, "a click tries again too");

  await change(page, 2, { away: false, transfer: null });
  assert.equal(await line(), "Phone \u00b7 2 min ago \u00b7 214 KB \u00b7 6 days left");
  assert.equal(await row(page, 2).locator(".btn").count(), 0);
  assert.equal(await count(page, "clip_paste"), 0);
});

test("a double click on Transfer does not cancel it", "popup.html", synced, async (page) => {
  await row(page, 2).locator(".get").dblclick();
  await settle(page);
  assert.equal(await count(page, "clip_transfer"), 1);
  assert.equal(await count(page, "clip_cancel_transfer"), 0);
  assert.equal(await count(page, "clip_paste"), 0);
});

test("a refused transfer says why, and can be tried again", "popup.html", synced, async (page) => {
  await page.evaluate(() => { window.__mock.fail.clip_transfer = "The phone is not connected."; });
  await row(page, 2).locator(".get").click();
  await settle(page);
  assert.equal(await page.textContent("#toast"), "The phone is not connected.");
  assert.ok(await visible(page, "#toast.err"));
  assert.equal(await row(page, 2).locator(".btn").textContent(), "Transfer");
  await row(page, 2).locator(".get").click();
  await settle(page);
  assert.equal(await count(page, "clip_transfer"), 2);
});

test("two devices: a row says where its file is, and does not ask one that is away", "popup.html",
  { config: { sync: { ...linked, several: true }, history: [
    { kind: "file", text: "a.pdf", file_count: 1, file_bytes: 219136, from_phone: true, away: true,
      home: "Tablet", home_there: false },
    { kind: "file", text: "b.pdf", file_count: 1, file_bytes: 219136, from_phone: true, away: true,
      home: "Phone", home_there: true },
    { kind: "file", text: "c.pdf", file_count: 1, file_bytes: 219136, from_phone: true, away: true },
  ] } }, async (page) => {
    const all = await ids(page);
    assert.deepEqual(await metas(page),
      ["On Tablet \u00b7 214 KB", "On Phone \u00b7 214 KB", "On phone \u00b7 214 KB"]);
    assert.ok(await row(page, 0).locator(".get").isDisabled());
    assert.equal(await row(page, 0).locator(".get").getAttribute("title"), "Tablet is not connected");
    await row(page, 0).click();
    await settle(page);
    assert.equal(await page.textContent("#toast"), "Tablet is not connected");
    assert.equal(await count(page, "clip_transfer"), 0);
    await row(page, 1).locator(".get").click();
    await settle(page);
    assert.deepEqual(await calls(page, "clip_transfer"), [{ id: all[1] }]);
    assert.equal((await metas(page))[1], "Waiting for Phone\u2026");
    // It comes back: the button works again.
    await change(page, 0, { home_there: true });
    assert.ok(await row(page, 0).locator(".get").isEnabled());
  });

test("two devices: a failed transfer and Enter wait for the device too, and ticked items say where", "popup.html",
  { config: { sync: { ...linked, several: true }, history: [
    { text: "Here", copied_ms: Date.now() - 2 * MIN },
    { kind: "file", text: "a.pdf", file_count: 1, file_bytes: 219136, from_phone: true, away: true,
      home: "Tablet", home_there: false, transfer: { state: "failed", done: 0, total: 1 } },
  ] } }, async (page) => {
    assert.ok(await row(page, 1).locator(".retry").isDisabled());
    assert.equal((await metas(page))[1], "Transfer failed");
    await press(page, "ArrowDown", "ArrowDown", "Enter");
    assert.equal(await page.textContent("#toast"), "Tablet is not connected");
    assert.equal(await count(page, "clip_transfer"), 0);
    await change(page, 1, { home_there: true });
    await row(page, 1).locator(".retry").click();
    await settle(page);
    assert.equal(await count(page, "clip_transfer"), 1);
    await change(page, 1, { transfer: null });
    await press(page, "Space", "ArrowUp", "Space", "Enter"); // both rows
    assert.equal(await page.textContent("#toast"),
      "Some items are still on your phone or tablet. Press Transfer first.");
    assert.equal(await count(page, "clip_paste"), 0);
  });

test("a row keeps its Cancel button while its device comes and goes", "popup.html",
  { config: { sync: { ...linked, several: true }, history: [
    { kind: "file", text: "a.pdf", file_count: 1, file_bytes: 219136, from_phone: true, away: true,
      home: "Tablet", home_there: true, transfer: { state: "moving", done: 5, total: 10 } },
  ] } }, async (page) => {
    await page.evaluate(() => { window.__kept = document.querySelector(".row .cancel"); });
    await change(page, 0, { home_there: false });
    assert.ok(await page.evaluate(() => window.__kept.isConnected));
    assert.equal((await metas(page))[0], "Transferring 50%");
    await change(page, 0, { transfer: null });
    assert.ok(await row(page, 0).locator(".get").isDisabled());
  });

test("pasting ticked items with one still on the phone asks for Transfer first", "popup.html", synced,
  async (page) => {
    const all = await ids(page);
    const toastText = () => page.textContent("#toast");
    await press(page, "Space", "ArrowDown", "ArrowDown", "Space"); // rows 1 and 3
    for (const go of [() => press(page, "Enter"), () => press(page, "Shift+Enter"),
      () => page.click("#paste"), () => page.click("#plain")]) {
      await page.evaluate(() => { document.getElementById("toast").textContent = ""; });
      await go();
      await settle(page);
      assert.equal(await toastText(), "Some items are still on the phone. Press Transfer first.");
    }
    assert.equal(await count(page, "clip_paste"), 0);
    assert.equal(await count(page, "clip_transfer"), 0);
    assert.deepEqual(await badges(page), ["1", "", "2", ""], "the ticks stay");

    await type(page, "From this"); // the away one is out of sight
    await press(page, "Enter");
    assert.equal(await count(page, "clip_paste"), 0);
    // It arrives while still out of sight.
    await page.evaluate((id) => { window.__mock.find(id).away = false; }, all[2]);
    await emit(page, "history-changed");
    await press(page, "Enter");
    assert.deepEqual(await last(page, "clip_paste"), { ids: [all[0], all[2]], plain: false });
  });

test("changes keep the ticks, the focus, the search, the scroll and the form", "popup.html",
  { config: { sync: linked, history: [
    ...phoneRows(), ...Array.from({ length: 30 }, (_, i) => ({ text: "Item " + i + " from a list" })),
  ] } }, async (page) => {
    await change(page, 2, { transfer: { state: "waiting", done: 0, total: 100 } });
    await press(page, "Space");
    for (let i = 0; i < 9; i++) await page.keyboard.press("ArrowDown");
    await settle(page);
    const before = { focus: await focused(page), scroll: await page.$eval("#list", (l) => l.scrollTop),
      badges: await badges(page) };
    assert.ok(before.scroll > 0);
    const node = await row(page, 5).elementHandle();
    for (let done = 10; done <= 60; done += 10) {
      await change(page, 2, { transfer: { state: "moving", done, total: 100 } });
    }
    assert.equal((await metas(page))[2], "Transferring 60%");
    assert.deepEqual(await focused(page), before.focus);
    assert.equal(await page.$eval("#list", (l) => l.scrollTop), before.scroll);
    assert.deepEqual(await badges(page), before.badges);
    assert.ok(await node.evaluate((n) => n.isConnected), "rows that did not change are not built again");

    await type(page, "from a list");
    const found = await ids(page);
    await emit(page, "history-changed");
    assert.equal(await page.inputValue("#q"), "from a list");
    assert.deepEqual(await ids(page), found);
    assert.equal(await page.textContent(".row mark"), "from a list");

    await page.click("#tab-saved");
    await page.click("#add-open");
    await page.fill("#add-text", "half typed");
    await emit(page, "history-changed");
    assert.equal(await page.inputValue("#add-text"), "half typed");
    assert.ok(await visible(page, "#add"));
    assert.equal(await page.evaluate(() => document.activeElement.id), "add-text");
  });

test("a change adds, removes and moves rows to match the list", "popup.html", synced, async (page) => {
  const all = await ids(page);
  const added = await page.evaluate(() => {
    window.__mock.history.splice(1, 1); // one went
    window.__mock.history.push(window.__mock.history.shift()); // the first moved to the end
    return window.__mock.add({ text: "New from the phone", from_phone: true });
  });
  await emit(page, "history-changed");
  assert.deepEqual(await ids(page), [added, all[2], all[3], all[0]]);
  assert.equal(await page.$$eval("#list > *", (x) => x.length), 4);
  await press(page, "ArrowDown", "Enter");
  assert.deepEqual(await last(page, "clip_paste"), { ids: [added], plain: false });
  await page.evaluate(() => { window.__mock.history.length = 0; });
  await emit(page, "history-changed");
  assert.equal(await page.$$eval("#list > *", (x) => x.length), 0);
  assert.equal(await page.textContent("#empty-title"), "Nothing copied yet");
});

test("many changes at once: one reload at a time, and none is lost", "popup.html", synced, async (page) => {
  await clear(page);
  await page.evaluate(async () => {
    const item = window.__mock.history[2];
    window.__mock.delay = 80;
    for (let done = 1; done <= 10; done++) {
      item.transfer = { state: "moving", done, total: 10 };
      window.__mock.emit("history-changed", {});
      await new Promise((r) => setTimeout(r, 10));
    }
  });
  await page.waitForFunction(() => document.querySelector(".row:nth-child(3) .m").textContent === "Transferring 100%",
    null, { timeout: 2000 });
  assert.ok((await count(page, "clip_list")) <= 3, "reloads are not piled up");
});

test("more rows still load while changes keep coming", "popup.html", { config: { scenario: "big" } },
  async (page) => {
    await page.evaluate(() => {
      window.__mock.delay = 40;
      window.__busy = setInterval(() => window.__mock.emit("history-changed", {}), 15);
    });
    await page.$eval("#list", (l) => { l.scrollTop = l.scrollHeight; });
    await page.waitForFunction(() => document.querySelectorAll(".row").length === 80, null, { timeout: 3000 });
    await page.evaluate(() => clearInterval(window.__busy));
    await page.waitForTimeout(200);
    assert.equal((await ids(page)).length, 80);
    assert.equal(new Set(await ids(page)).size, 80);
  });

test("names and messages from the phone are never read as HTML", "popup.html",
  { config: { sync: linked, history: [
    { kind: "file", text: "<img src=x onerror=alert(1)>.pdf", file_count: 1, file_bytes: 10, away: true,
      from_phone: true, thumb: "javascript:alert(1)" },
    { text: "</div><script>alert(2)</script><b>x</b>", away: true, from_phone: true },
    { kind: "photo", text: "\"><iframe src=x>", away: true, from_phone: true, thumb: "https://example.com/x.png" },
  ] } }, async (page) => {
    const injected = () => page.$$eval("#list img, #list b, #list script, #list iframe, #toast *", (x) => x.length);
    assert.deepEqual(await titles(page), ["<img src=x onerror=alert(1)>.pdf",
      "</div><script>alert(2)</script><b>x</b>", "\"><iframe src=x>"]);
    assert.equal(await injected(), 0);
    await change(page, 0, { transfer: { state: "moving", done: 1, total: 2 } });
    await page.evaluate(() => { window.__mock.fail.clip_transfer = "<img src=x onerror=alert(3)>"; });
    await row(page, 1).locator(".get").click();
    await settle(page);
    assert.equal(await page.textContent("#toast"), "<img src=x onerror=alert(3)>");
    await type(page, "script");
    assert.equal(await injected(), 0);
  });

/* ---------- settings ---------- */

test("the two sync switches; the second waits for the first", "index.html", {}, async (page) => {
  const on = (id) => page.getAttribute(id, "aria-checked");
  assert.equal(await on("#sync"), "true");
  assert.equal(await on("#phone-clip"), "true");
  assert.ok(!(await page.isDisabled("#phone-clip")));
  assert.match(await page.textContent("#l-sync"), /Copies appear on both devices\./);
  assert.match(await page.textContent("#l-phone-clip"),
    /What you copy on the phone can be pasted here with Ctrl\+V\./);
  await page.click("#phone-clip");
  assert.deepEqual(await last(page, "set_clipboard_option"), { name: "phone_clipboard", value: false });
  assert.equal(await on("#phone-clip"), "false");
  await page.click("#sync");
  assert.deepEqual(await last(page, "set_clipboard_option"), { name: "sync", value: false });
  assert.equal(await on("#sync"), "false");
  assert.ok(await page.isDisabled("#phone-clip"));
  assert.equal(await on("#phone-clip"), "false", "it keeps its choice");
  await clear(page);
  await page.click("#phone-clip", { force: true });
  assert.equal(await count(page, "set_clipboard_option"), 0);
  await page.click("#sync");
  assert.ok(!(await page.isDisabled("#phone-clip")));
  await page.evaluate(() => {
    const state = window.__mock.state();
    state.settings.clipboard.sync = false; // turned off somewhere else
    window.__mock.emit("state", state);
  });
  assert.equal(await on("#sync"), "false");
  assert.ok(await page.isDisabled("#phone-clip"));
});


test("Clipboard is the first and default page", "index.html", {}, async (page) => {
  assert.deepEqual(await page.$$eval(".side button", (b) => b.map((x) => x.textContent.trim())),
    ["Clipboard", "Audio", "Stats", "Phones", "Camera", "Shortcuts", "Claude", "General"]);
  assert.ok(await visible(page, "#page-clipboard"));
  assert.ok(!(await visible(page, "#page-audio")));
  assert.equal(await page.inputValue("#max"), "2");
  assert.equal(await page.inputValue("#unit"), "gb");
  assert.equal(await page.inputValue("#text-days"), "30");
  assert.equal(await page.textContent("#usage"), "128 items, 45 MB now.");
  assert.deepEqual(await page.$$eval("#page-clipboard .set:first-of-type .fr > span", (x) =>
    x.map((y) => y.firstChild.textContent)),
  ["Sync with phone", "Phone copies go to the clipboard", "Show passwords as dots"]);
});

test("no row for a clipboard from before the update when there is none", "index.html", {}, async (page) => {
  assert.ok(!(await visible(page, "#old-clip")));
});

test("the clipboard from before the update is deleted after one question", "index.html",
  { config: { oldUntil: new Date(2027, 0, 16, 12).getTime() } }, async (page) => {
    assert.match(await page.textContent("#old-clip"), /Clipboard before the update/);
    assert.equal(await page.textContent("#old-clip-until"), "Kept until 16 January 2027, in case something is missing.");
    await page.click("#old-clip-delete");
    assert.equal(await page.textContent("#confirm-title"), "Delete the clipboard from before the update?");
    assert.match(await page.textContent("#confirm-text"), /what was deleted since, passwords too.*no way back/);
    assert.equal(await page.textContent("#confirm-now"), "Delete now");
    assert.ok(!(await visible(page, "#confirm-later")));
    assert.equal(await page.evaluate(() => document.activeElement.id), "confirm-cancel");
    await press(page, "Escape");
    assert.equal(await count(page, "clip_delete_old"), 0, "it asks first");

    await page.evaluate(() => { window.__mock.fail.clip_delete_old = "Could not delete it. Try again."; });
    await page.click("#old-clip-delete");
    await page.click("#confirm-now");
    await settle(page);
    assert.match(await page.textContent("#error"), /Could not delete/);
    assert.ok(await visible(page, "#old-clip"), "it is still there");
    await page.evaluate(() => { delete window.__mock.fail.clip_delete_old; });
    await page.click("#old-clip-delete");
    await page.click("#confirm-now");
    await settle(page);
    assert.equal(await count(page, "clip_delete_old"), 2);
    assert.ok(!(await visible(page, "#old-clip")));
    assert.deepEqual(await page.evaluate(() => window.__mock.calls.filter((c) => c.cmd === "clip_delete_old").pop().args),
      { after: false });
  });

test("the clipboard from before the update is put back after one question", "index.html",
  { config: { oldUntil: new Date(2027, 0, 16, 12).getTime() } }, async (page) => {
    assert.deepEqual(await page.locator("#old-clip button").allTextContents(), ["Put back", "Delete now"]);
    assert.ok(!(await visible(page, "#after-clip")));
    await page.click("#old-clip-back");
    assert.equal(await page.textContent("#confirm-title"), "Put the old clipboard back?");
    const text = await page.textContent("#confirm-text");
    assert.match(text, /turn off \u201cSync with phone\u201d here, or put it back on your other devices too/);
    assert.match(text, /goes back to 2 January 2027\. What you copied since then leaves the list/);
    assert.match(text, /Your clipboard of today is kept aside for 14 days, then deleted\./);
    assert.equal(await page.evaluate(() => document.activeElement.id), "confirm-cancel");
    await press(page, "Escape");
    assert.equal(await count(page, "clip_go_back"), 0, "it asks first");
    await page.click("#old-clip-back");
    assert.equal(await page.textContent("#confirm-now"), "Put back");
    await page.click("#confirm-now");
    await settle(page);
    assert.equal(await count(page, "clip_go_back"), 1);

    assert.match(await page.textContent("#after-clip"), /Clipboard from after the update/);
    assert.equal(await page.textContent("#after-clip-until"), "Kept until 16 January 2027, in case something is missing.");
    await page.click("#after-clip-delete");
    assert.equal(await page.textContent("#confirm-title"), "Delete the clipboard from after the update?");
    await page.click("#confirm-now");
    await settle(page);
    assert.deepEqual(await page.evaluate(() => window.__mock.calls.filter((c) => c.cmd === "clip_delete_old").pop().args),
      { after: true });
    assert.ok(!(await visible(page, "#after-clip")) && (await visible(page, "#old-clip")));
  });

test("a way back that cannot be finished now says what to do", "index.html",
  { config: { oldUntil: new Date(2027, 0, 16, 12).getTime(), backWaits: true } }, async (page) => {
    await page.click("#old-clip-back");
    await page.click("#confirm-now");
    await settle(page);
    assert.equal(await page.textContent("#error"), "Close and start Tether to finish.");
    assert.match(await page.textContent("#old-clip-until"), /^Close and start Tether to finish\. Quit is in the menu/);
    assert.ok(!(await visible(page, "#old-clip-back")) && !(await visible(page, "#old-clip-delete")));
    assert.ok(!(await visible(page, "#clip-problem")), "nothing is wrong with the disk");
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
  assert.equal(await page.textContent("#confirm-now"), "Restart Explorer now");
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

/* ---------- theme ---------- */

const DARK = { win: "#0E1428", card: "#151C38", raise: "#1D2547", line: "#2A3360", sel: "#262D66", warnbg: "#3A2F12",
  badbg: "#3A1F2C" };
const BLACK = { win: "#000000", card: "#0B0D18", raise: "#151626", line: "#242542", sel: "#1F1D46", warnbg: "#2A2208",
  badbg: "#2B141E" };
const OTHER = ["tx", "mu", "acc", "onacc", "seltx", "ic", "ok", "warn", "bad", "sh"];

const general = (page) => page.click('[data-page="general"]');
const theme = (page) => page.$$eval('[name="theme"]', (all) => all.filter((x) => x.checked).map((x) => x.value));
const token = (page, name) => page.evaluate((n) => getComputedStyle(document.documentElement)
  .getPropertyValue("--" + n).trim(), name);
const tokens = async (page, names) => Object.fromEntries(await Promise.all(
  names.map(async (n) => [n, await token(page, n)])));
// What is behind the page, as #RRGGBB.
const behind = (page) => page.evaluate(() => "#" + getComputedStyle(document.body).backgroundColor.match(/\d+/g)
  .slice(0, 3).map((n) => Number(n).toString(16).padStart(2, "0")).join("").toUpperCase());

/* ---------- Claude page ---------- */

const claudePage = (page) => page.click('[data-page="claude"]');
const switchesOf = (page) => page.$$eval("#page-claude .sw", (s) =>
  s.map((x) => [x.id, x.getAttribute("aria-checked"), x.disabled]));

test("everything for Claude is off at first, and the other two wait for the first switch", "index.html", {},
  async (page) => {
    assert.equal(await count(page, "claude_state"), 0, "nothing is asked before the page is opened");
    await claudePage(page);
    await settle(page);
    assert.deepEqual(await switchesOf(page),
      [["cl-on", "false", false], ["cl-power", "false", true], ["cl-clipboard", "false", true]]);
    await page.click("#cl-on");
    assert.deepEqual(await last(page, "set_claude"), { name: "on", value: true });
    await page.click("#cl-power");
    assert.deepEqual(await last(page, "set_claude"), { name: "power", value: true });
    await page.click("#cl-clipboard");
    assert.deepEqual(await last(page, "set_claude"), { name: "clipboard", value: true });
    await page.click("#cl-on");
    assert.deepEqual(await last(page, "set_claude"), { name: "on", value: false });
    await settle(page);
    assert.deepEqual(await switchesOf(page),
      [["cl-on", "false", false], ["cl-power", "true", true], ["cl-clipboard", "true", true]], "what was chosen stays");
  });

test("the clipboard switch says what it gives away", "index.html", {}, async (page) => {
  await claudePage(page);
  const words = await page.textContent("#l-cl-clipboard");
  assert.ok(words.includes("Claude can read what you copied. That can include passwords, and it is sent to Claude."));
});

test("a switch that could not be saved stays as it was and says why", "index.html", {}, async (page) => {
  await claudePage(page);
  await page.evaluate(() => { window.__mock.fail.set_claude = "Could not save the setting. Is the disk full?"; });
  await page.click("#cl-on");
  await settle(page);
  assert.equal(await page.getAttribute("#cl-on", "aria-checked"), "false");
  assert.ok(await visible(page, "#error"));
});

test("the lines for connecting are shown and copied as they are", "index.html", {}, async (page) => {
  await claudePage(page);
  await settle(page);
  const wanted = await page.evaluate(() => window.__mock.claude);
  assert.equal(await page.textContent("#cl-code"), wanted.code);
  assert.equal(await page.textContent("#cl-desktop"), wanted.desktop);
  assert.ok(wanted.code.includes('"C:\\Users\\My Name\\AppData\\Local\\Tether\\tether.exe" --mcp'));
  await page.evaluate(() => {
    window.copied = [];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t) => { window.copied.push(t); } } });
  });
  await page.click('[data-copy="cl-code"]');
  await page.click('[data-copy="cl-desktop"]');
  assert.deepEqual(await page.evaluate(() => window.copied), [wanted.code, wanted.desktop]);
  assert.equal(await page.textContent('[data-copy="cl-code"]'), "Copied");
  await page.waitForFunction(() => document.querySelector('[data-copy="cl-code"]').textContent === "Copy");
});

test("where copying is not allowed the line is marked for Ctrl+C", "index.html", {}, async (page) => {
  await claudePage(page);
  await settle(page);
  await page.evaluate(() => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async () => { throw new Error("no"); } } });
  });
  await page.click('[data-copy="cl-code"]');
  assert.equal(await page.textContent('[data-copy="cl-code"]'), "Press Ctrl+C");
  assert.equal(await page.evaluate(() => window.getSelection().toString()), await page.textContent("#cl-code"));
});

test("what Claude did last is listed with its time, the newest first, and never as HTML", "index.html",
  { config: { claude: { on: true } } }, async (page) => {
    await claudePage(page);
    await settle(page);
    assert.ok(await visible(page, "#cl-none"));
    assert.equal(await page.$$eval("#cl-lines li", (l) => l.length), 0);
    await page.evaluate(() => {
      const at = (days, hour, minute) => {
        const d = new Date();
        d.setDate(d.getDate() - days);
        return d.setHours(hour, minute, 0, 0);
      };
      window.__mock.claude.lines = [
        { words: "Claude set the volume to 30", at: at(0, 0, 0) },
        { words: "Claude's timer was cancelled: <img src=x onerror=alert(1)>", at: at(1, 14, 2) },
        { words: "Claude opened Paint", at: new Date(2020, 11, 26, 9, 5).getTime() },
      ];
    });
    await emit(page, "claude");
    const rows = await page.$$eval("#cl-lines li", (l) => l.map((x) => [...x.children].map((c) => c.textContent)));
    assert.deepEqual(rows, [["Claude set the volume to 30", "00:00"],
      ["Claude's timer was cancelled: <img src=x onerror=alert(1)>", "Yesterday, 14:02"], ["Claude opened Paint", "Dec 26, 09:05"]]);
    assert.equal(await page.$$eval("#cl-lines img", (l) => l.length), 0);
    assert.ok(!(await visible(page, "#cl-none")));
  });

test("a running timer of Claude's is on top of the list, whatever is in it, until it is gone", "index.html",
  { config: { claude: { on: true } } }, async (page) => {
    await claudePage(page);
    await settle(page);
    assert.ok(!(await visible(page, "#cl-timer")));
    const set = (timer, lines) => page.evaluate(([t, l]) => Object.assign(window.__mock.claude, { timer: t, lines: l }), [timer, lines]);
    const today = await page.evaluate(() => new Date().setHours(23, 0, 0, 0));
    await set({ number: 7, then: "shut down", at: today }, []);
    await emit(page, "claude");
    assert.equal(await page.textContent("#cl-timer-words"), "Claude's timer: shut down at 23:00");
    assert.ok(await visible(page, "#cl-timer") && !(await visible(page, "#cl-none")));
    await set({ number: 7, then: "shut down", at: today }, Array.from({ length: 40 }, (_, i) => ({ words: "Claude did " + i, at: today })));
    await emit(page, "claude");
    assert.ok(await page.evaluate(() => document.getElementById("cl-timer").getBoundingClientRect().bottom
      <= document.querySelector("#cl-lines li").getBoundingClientRect().top));
    // Past midnight the day is said.
    const day = await page.evaluate(() => { const d = new Date(); d.setDate(d.getDate() + 1); return d.setHours(0, 30, 0, 0); });
    await set({ number: 8, then: "sleep", at: day }, []);
    await emit(page, "claude");
    assert.equal(await page.textContent("#cl-timer-words"),
      "Claude's timer: sleep on " + new Date(day).toLocaleDateString("en-US", { weekday: "long" }) + " at 00:30");
    await set(null, []);
    await emit(page, "claude");
    assert.ok(!(await visible(page, "#cl-timer")) && await visible(page, "#cl-none"));
  });

test("\"Cancel timer\" cancels the one that is shown, with every switch as it is", "index.html",
  { config: { claude: { on: true, power: true }, claudeTimer: { number: 7, then: "shut down", at: Date.now() } } },
  async (page) => {
    await claudePage(page);
    await settle(page);
    await page.evaluate(() => { window.__mock.fail.cancel_claude_timer = "Tether is closing."; });
    await page.click("#cl-timer-cancel");
    await settle(page);
    assert.ok(await visible(page, "#cl-timer"));
    assert.equal(await page.textContent("#error"), "Tether is closing.");
    await page.evaluate(() => { delete window.__mock.fail.cancel_claude_timer; });
    const button = page.getByRole("button", { name: "Cancel timer", exact: true });
    await button.focus();
    await page.keyboard.press("Enter");
    await settle(page);
    assert.deepEqual(await last(page, "cancel_claude_timer"), { number: 7 });
    assert.ok(!(await visible(page, "#cl-timer")) && !(await visible(page, "#error")));
    assert.equal(await page.textContent("#cl-lines li span"), "You cancelled Claude's timer");
    assert.equal(await page.evaluate(() => document.activeElement.id), "h-cl-lines", "the keyboard stays at the list");
    assert.equal(await count(page, "set_claude"), 0);
  });

test("the page says where else the desktop app may keep its file", "index.html", {}, async (page) => {
  await claudePage(page);
  const words = await page.textContent("#cl-elsewhere");
  assert.ok(words.includes("may read another file") && words.includes("claude_desktop_config.json"));
  assert.ok(words.includes("%LOCALAPPDATA%\\Claude-Data"));
});

test("nothing is asked for while the page Claude is not shown", "index.html", {}, async (page) => {
  await emit(page, "claude");
  assert.equal(await count(page, "claude_state"), 0);
  await claudePage(page);
  await settle(page);
  assert.equal(await count(page, "claude_state"), 1);
  await emit(page, "claude");
  assert.equal(await count(page, "claude_state"), 2);
  await page.click('[data-page="general"]');
  await emit(page, "claude");
  assert.equal(await count(page, "claude_state"), 2);
});

test("a pipe that could not be made is said on the page", "index.html",
  { config: { claude: { on: true }, claudeFailed: true } }, async (page) => {
    await claudePage(page);
    await settle(page);
    assert.ok(await visible(page, "#cl-failed"));
  });

test("the page Claude has nothing wider than the window", "index.html",
  { viewport: { width: 680, height: 440 }, config: { claude: { on: true },
    claudeTimer: { number: 1, then: "shut down", at: Date.now() },
    claudeLines: [{ words: "Claude opened " + "x".repeat(300), at: Date.now() }] } }, async (page) => {
    await claudePage(page);
    await settle(page);
    assert.ok(await page.$eval(".main", (m) => m.scrollWidth <= m.clientWidth));
  });

test("Theme is the first row of General, with System chosen", "index.html", {}, async (page) => {
  await general(page);
  const group = page.locator("#page-general .fr").first().getByRole("radiogroup", { name: "Theme", exact: true });
  assert.deepEqual(await group.locator("label").allTextContents(), ["System", "Dark", "Black", "Light"]);
  assert.deepEqual(await theme(page), ["system"]);
  assert.equal(await page.textContent("#theme-help"), "System follows Windows.");
  assert.equal(await group.getAttribute("aria-describedby"), "theme-help");
  assert.equal(await behind(page), DARK.win, "as today");
  await page.emulateMedia({ colorScheme: "light" });
  assert.equal(await behind(page), "#F3F5FC", "follows Windows");
});

test("the saved theme is the chosen one", "index.html", { scheme: "black" }, async (page) => {
  await general(page);
  assert.deepEqual(await theme(page), ["black"]);
});

test("a click on a theme saves it and shows it at once", "index.html", {}, async (page) => {
  await general(page);
  for (const [name, win] of [["Black", BLACK.win], ["Dark", DARK.win], ["Black", BLACK.win], ["System", DARK.win]]) {
    await page.locator("#page-general label", { hasText: name }).click();
    assert.deepEqual(await last(page, "set_theme"), { theme: name.toLowerCase() });
    assert.deepEqual(await theme(page), [name.toLowerCase()]);
    assert.equal(await behind(page), win, name);
  }
  assert.equal(await count(page, "set_theme"), 4);
  await page.locator("#page-general label", { hasText: "Light" }).click();
  await page.emulateMedia({ colorScheme: "light" });
  assert.equal(await behind(page), "#F3F5FC");
});

test("themes are chosen with the arrow keys, and Tab passes them in one step", "index.html", {}, async (page) => {
  await general(page);
  await page.locator('[data-page="general"]').focus();
  await page.keyboard.press("Tab");
  const radio = (name) => page.getByRole("radio", { name, exact: true });
  const isFocused = (name) => radio(name).evaluate((x) => x === document.activeElement);
  assert.ok(await isFocused("System"));
  await press(page, "ArrowRight", "ArrowRight");
  assert.ok(await isFocused("Black"));
  assert.ok(await radio("Black").isChecked());
  assert.equal(await behind(page), BLACK.win);
  assert.deepEqual((await calls(page, "set_theme")).map((c) => c.theme), ["dark", "black"]);
  assert.notEqual(await page.locator("label", { hasText: "Black" }).evaluate((x) => getComputedStyle(x).outlineStyle),
    "none", "the focus is seen");
  await press(page, "ArrowLeft");
  assert.deepEqual(await theme(page), ["dark"]);
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.id), "start");
});

test("a theme that could not be saved is not shown as chosen", "index.html", {}, async (page) => {
  await general(page);
  await page.evaluate(() => { window.__mock.fail.set_theme = "Could not save the setting. Is the disk full?"; });
  await page.locator("#page-general label", { hasText: "Black" }).click();
  await settle(page);
  assert.deepEqual(await theme(page), ["system"]);
  assert.equal(await behind(page), DARK.win);
  assert.equal(await page.textContent("#error"), "Could not save the setting. Is the disk full?");
});

// Clicks these themes one right after the other, as a held arrow key does.
const quickly = (page, ...names) => page.evaluate((all) => {
  for (const name of all) document.querySelector('[name="theme"][value="' + name + '"]').click();
}, names);

test("of quick choices the last one is saved last", "index.html", {}, async (page) => {
  await general(page);
  await page.evaluate(() => { window.__mock.slow.set_theme = [120, 60, 10]; });
  await quickly(page, "dark", "light", "black");
  assert.deepEqual(await theme(page), ["black"]);
  await page.waitForTimeout(60);
  assert.equal(await count(page, "set_theme"), 1, "one at a time");
  await page.waitForTimeout(240);
  assert.deepEqual((await calls(page, "set_theme")).map((c) => c.theme), ["dark", "black"]);
  assert.equal(await page.evaluate(() => window.__mock.state().settings.theme), "black");
  assert.deepEqual(await theme(page), ["black"]);
  assert.equal(await behind(page), BLACK.win);
});

test("when the second of two quick choices is not saved, the first is shown", "index.html", {}, async (page) => {
  await general(page);
  await page.evaluate(() => { window.__mock.slow.set_theme = [60, 120]; });
  await quickly(page, "black", "light");
  await page.waitForFunction(() => window.__mock.named("set_theme").length === 2);
  await page.evaluate(() => { window.__mock.fail.set_theme = "Could not save the setting. Is the disk full?"; });
  await page.waitForTimeout(240);
  assert.equal(await page.evaluate(() => window.__mock.state().settings.theme), "black");
  assert.deepEqual(await theme(page), ["black"]);
  assert.equal(await behind(page), BLACK.win);
  assert.ok(await visible(page, "#error"));
  await page.evaluate(() => { window.__mock.fail = {}; });
  await quickly(page, "dark");
  await settle(page);
  assert.deepEqual(await theme(page), ["dark"], "and choosing still works");
});

test("in high contrast the chosen theme is seen, and the focus on it", "index.html", {}, async (page) => {
  await page.emulateMedia({ forcedColors: "active" });
  await general(page);
  const outline = (name) => page.locator("#page-general label", { hasText: name }).evaluate((x) => {
    const s = getComputedStyle(x);
    return s.outlineStyle === "none" ? "none" : [s.outlineStyle, s.outlineWidth, s.outlineOffset].join(" ");
  });
  const chosen = await outline("System");
  assert.notEqual(chosen, "none");
  assert.equal(await outline("Dark"), "none");
  await page.locator('[data-page="general"]').focus();
  await page.keyboard.press("Tab");
  const both = await outline("System");
  assert.ok(both !== "none" && both !== chosen, "focus on the chosen one: " + both);
  // Focused but not chosen, as while an earlier choice comes back after a failed save.
  await page.evaluate(() => { document.querySelector('[name="theme"][value="dark"]').checked = true; });
  const focus = await outline("System");
  assert.ok(focus !== "none" && focus !== chosen && focus !== both, "focus alone: " + focus);
  assert.equal(await outline("Dark"), chosen);
});

for (const file of ["index.html", "popup.html"]) {
  test("Black in " + file + " is Dark with seven other colors", file, { scheme: "black" }, async (page) => {
    assert.equal(await behind(page), "#000000");
    assert.deepEqual(await tokens(page, Object.keys(BLACK)), BLACK);
    const rest = await tokens(page, OTHER);
    await page.evaluate(() => window.setBlack(false));
    assert.equal(await behind(page), DARK.win, "changes without a new page");
    assert.deepEqual(await tokens(page, Object.keys(DARK)), DARK);
    assert.deepEqual(await tokens(page, OTHER), rest);
  });
}

test("the words of the sharing bar fit beside Stop", "screenbar.html", {}, async (page) => {
  await page.waitForFunction(() => window.__mock.named("screen_shape").length === 1);
  assert.equal(await page.locator(".words").textContent(), "Your phone or tablet is viewing this screen");
  assert.deepEqual(await page.evaluate(() => {
    const words = document.querySelector(".words");
    return [document.body.scrollWidth - document.body.clientWidth, words.scrollWidth - words.clientWidth];
  }), [0, 0]);
});

test("the sharing bar stops, and offers the screen back only while a monitor has the phone's shape", "screenbar.html", {},
  async (page) => {
    const offered = () => page.locator("#back").isVisible();
    await page.waitForFunction(() => window.__mock.named("screen_shape").length === 1);
    assert.equal(await offered(), false);
    await page.evaluate(() => { window.__phones.shape(true); return window.look(); });
    assert.equal(await offered(), true);
    await page.click("#back");
    await page.waitForFunction(() => window.__mock.named("screen_shape_back").length === 1);
    await page.waitForFunction(() => document.getElementById("back").hidden);
    assert.equal(await page.evaluate(() => window.__mock.named("screen_stop").length), 0, "the phone goes on watching");
    await page.click("#stop");
    assert.equal(await page.evaluate(() => window.__mock.named("screen_stop").length), 1);
  });

test("without a phone the bar only says that the screen is not back, and offers that", "screenbar.html",
  { config: { phones: { shaped: true, watched: false } }, viewport: { width: 640, height: 48 } }, async (page) => {
    await page.waitForSelector("#back:visible");
    assert.ok((await page.locator(".words").boundingBox()).height < 20, "in one line");
    assert.equal(await page.locator("#stop").isVisible(), false);
    assert.equal(await page.locator(".words").textContent(), "The screen is not as it was before");
    await page.evaluate(() => { window.__phones.shape(true); return window.look(); });
    assert.equal(await page.locator("#stop").isVisible(), true);
    assert.equal(await page.locator(".words").textContent(), "Your phone or tablet is viewing this screen");
  });

// A screen of 1920 x 1080 with the shape of a tablet that stands, at a display scale of 150%.
for (const [watched, buttons] of [[true, ["back", "stop"]], [false, ["back", "open", "leave"]]]) {
  test(`on a very narrow screen the sharing bar keeps its buttons${watched ? "" : ", also without a phone"}`, "screenbar.html",
    { config: { phones: { shaped: true, watched, note: watched ? null : "The screen is not as it was before" } },
      viewport: { width: 450, height: 48 } }, async (page) => {
      await page.waitForSelector("#back:visible");
      for (const id of buttons) {
        const box = await page.locator("#" + id).boundingBox();
        assert.ok(box && box.x >= 0 && box.x + box.width <= 450 && box.height < 40, id + " " + JSON.stringify(box));
      }
    });
}

const KEPT = "Windows kept 120 Hz on this screen. You can change it in Windows\u2019 display settings.";
const LONG = "Windows kept a display scale of 150% on the screen \u201cGeneric PnP Monitor\u201d. "
  + "You can change it in Windows\u2019 display settings.";

test("the sharing bar says which size the phone set, and it fits", "screenbar.html",
  { config: { phones: { shaped: true, size: [3840, 2160] } }, viewport: { width: 650, height: 48 } }, async (page) => {
    await page.waitForSelector("#back:visible");
    assert.equal(await page.locator(".words").textContent(), "Your phone or tablet set this screen to 3840 x 2160");
    assert.equal(await page.locator("#open").isVisible() || await page.locator("#leave").isVisible(), false);
    const over = () => page.evaluate(() => {
      const words = document.querySelector(".words");
      return [document.body.scrollWidth - document.body.clientWidth, words.scrollWidth - words.clientWidth];
    });
    assert.deepEqual(await over(), [0, 0]);
    await page.click("#back");
    await page.waitForFunction(() => document.getElementById("back").hidden);
    assert.equal(await page.locator(".words").textContent(), "Your phone or tablet is viewing this screen");
  });

test("with two screens the sharing bar names the one the phone set, and it fits", "screenbar.html",
  { config: { phones: { shaped: true, size: [3840, 2160], on: "Generic PnP Monitor" } }, viewport: { width: 800, height: 48 } },
  async (page) => {
    await page.waitForSelector("#back:visible");
    assert.equal(await page.locator(".words").textContent(), "Your phone or tablet set the screen \u201cGeneric PnP Monitor\u201d to 3840 x 2160");
    const over = () => page.evaluate(() => {
      const words = document.querySelector(".words");
      return [document.body.scrollWidth - document.body.clientWidth, words.scrollWidth - words.clientWidth];
    });
    assert.deepEqual(await over(), [0, 0]);
    // A longer name gives way, and never the buttons.
    await page.evaluate(() => { window.__phones.on("A monitor with quite a long name of its own"); return window.look(); });
    assert.equal((await over())[0], 0);
    assert.equal(await page.locator("#stop").isVisible(), true);
  });

for (const [note, shaped] of [[KEPT, false], [LONG, true]]) {
  test(`what Windows did not put back is said and can be closed${shaped ? ", or tried again" : ""}`, "screenbar.html",
    { config: { phones: { shaped, note, watched: false } }, viewport: { width: shaped ? 790 : 640, height: 64 } }, async (page) => {
      await page.waitForSelector("#open:visible");
      assert.equal(await page.locator(".words").textContent(), note);
      assert.equal(await page.locator("#back").isVisible(), shaped);
      assert.equal(await page.locator("#stop").isVisible(), false);
      const cut = await page.evaluate(() => {
        const words = document.querySelector(".words").getBoundingClientRect();
        return words.top < 0 || words.bottom > innerHeight || document.body.scrollWidth > document.body.clientWidth;
      });
      assert.equal(cut, false);
      await page.click("#open");
      await page.click("#leave");
      const named = (name) => page.evaluate((n) => window.__mock.named(n).length, name);
      assert.deepEqual([await named("screen_settings"), await named("screen_leave")], [1, 1]);
    });
}

test("everything on the wide sharing bar fits", "screenbar.html",
  { config: { phones: { shaped: true } }, viewport: { width: 560, height: 48 } }, async (page) => {
    await page.waitForSelector("#back:visible");
    const over = await page.evaluate(() => {
      const words = document.querySelector(".words");
      return [document.body.scrollWidth - document.body.clientWidth, words.scrollWidth - words.clientWidth];
    });
    assert.deepEqual(over, [0, 0]);
  });

test("Black in the sharing bar is Dark with its own three colors", "screenbar.html", { scheme: "black" }, async (page) => {
  const own = ["card", "line", "badbg"];
  const pick = (from) => Object.fromEntries(own.map((n) => [n, from[n]]));
  assert.equal(await behind(page), BLACK.card);
  assert.deepEqual(await tokens(page, own), pick(BLACK));
  const rest = await tokens(page, ["tx", "bad"]);
  await page.evaluate(() => window.setBlack(false));
  assert.equal(await behind(page), DARK.card);
  assert.deepEqual(await tokens(page, own), pick(DARK));
  assert.deepEqual(await tokens(page, ["tx", "bad"]), rest);
});

for (const file of ["index.html", "popup.html", "screenbar.html"]) {
  test("Black is there before " + file + " has a body to paint", file, { scheme: "black" }, async (page) => {
    await page.addInitScript(() => {
      new MutationObserver((_, me) => {
        if (!document.body) return;
        me.disconnect();
        window.__atBody = document.documentElement.hasAttribute("data-black");
      }).observe(document, { childList: true, subtree: true });
    });
    await page.reload();
    assert.equal(await page.evaluate(() => window.__atBody), true);
  });
}

const rust = fs.readFileSync(path.join(__dirname, "..", "src", "theme.rs"), "utf8");

test("the pages know the two names theme.rs calls them by", "index.html", {}, async (page) => {
  const start = rust.match(/"(window\.\w+ = true;)"/)[1];
  const change = rust.match(/"(window\.\w+\()\{black\}\)"/)[1];
  const black = () => page.evaluate(() => document.documentElement.hasAttribute("data-black"));
  await page.evaluate(change + "true)");
  assert.equal(await black(), true);
  await page.evaluate(change + "false)");
  assert.equal(await black(), false);
  await page.addInitScript(start);
  await page.reload();
  assert.equal(await black(), true);
});

test("the windows are painted in the colors of their pages", "index.html", {}, async (page) => {
  const painted = (name) => rust.match(new RegExp("const " + name + ": .*= \\[(.*)\\];"))[1]
    .match(/0x[0-9A-F]{6}/g).map((x) => x.replace("0x", "#"));
  const shown = [];
  for (const [scheme, black] of [["light", false], ["dark", false], ["dark", true]]) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.evaluate((b) => window.setBlack(b), black);
    shown.push(await tokens(page, ["win", "card"]));
  }
  assert.deepEqual(painted("PAGE"), shown.map((x) => x.win));
  assert.deepEqual(painted("BAR"), shown.map((x) => x.card));
});

test("text in Black is readable on everything it stands on", "index.html", { scheme: "black" }, async (page) => {
  const all = await tokens(page, [...Object.keys(BLACK), ...OTHER]);
  const light = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
    .reduce((sum, c, i) => sum + c * [0.2126, 0.7152, 0.0722][i], 0);
  const ratio = (a, b) => {
    const [low, high] = [light(all[a]), light(all[b])].sort((x, y) => x - y);
    return (high + 0.05) / (low + 0.05);
  };
  const pairs = [["warn", "warnbg"], ["bad", "badbg"], ["onacc", "acc"]];
  for (const on of ["win", "card", "raise", "sel"]) {
    for (const text of ["tx", "mu", "acc", "seltx", "ic", "bad"]) pairs.push([text, on]);
  }
  const poor = pairs.map(([a, b]) => [a + " on " + b, ratio(a, b)]).filter(([, r]) => r < 4.5);
  assert.deepEqual(poor, []);
});

/* ---------- Stats ---------- */

// The page with a clock of the test's own, so that a minute takes no minute.
async function statsPage(page) {
  await page.clock.install();
  await page.click('[data-page="stats"]');
  await pass(page, 100);
}
async function pass(page, millis) {
  // In steps: every answer has to arrive before the next is asked for.
  for (let left = millis; left > 0; left -= 250) await page.clock.runFor(Math.min(250, left));
  await settle(page);
}
const giveStats = (page, stats) => page.evaluate((s) => {
  window.__mock.look = { seen: true, stats: { ...window.__mock.calm, ...s } };
}, stats);
const cardOf = (page, title) => page.locator(".sc", { has: page.getByRole("heading", { name: title, exact: true }) });
const cardTitles = (page) => page.$$eval(".sc h2", (h) => h.map((x) => x.textContent));
// Where each piece of a card's first line starts and ends, from 0, a minute ago, to 100, now.
const spans = (page, title) => cardOf(page, title).locator(".line").first().evaluate((line) =>
  line.getAttribute("d").split("M").slice(1).map((piece) => {
    const x = piece.split("L").map((point) => Number(point.split(" ")[0]));
    return [Math.round(x[0]), Math.round(x.at(-1))];
  }));

test("this PC is read only while the page Stats is shown", "index.html", {}, async (page) => {
  await page.clock.install();
  await pass(page, 5000);
  assert.equal(await count(page, "pc_stats"), 0);
  await page.click('[data-page="stats"]');
  await pass(page, 5000);
  const read = await count(page, "pc_stats");
  assert.ok(read >= 4 && read <= 8, read + " readings in five seconds");
  assert.equal(await page.textContent("#st-live"), "Live");
  await page.click('[data-page="general"]');
  await settle(page);
  const left = await count(page, "pc_stats");
  await pass(page, 20000);
  assert.equal(await count(page, "pc_stats"), left);
  await page.click('[data-page="stats"]');
  await pass(page, 1000);
  assert.ok(await count(page, "pc_stats") > left);
  assert.equal(await page.textContent("#st-live"), "Live");
});

test("a hidden page and a minimized window stop the readings of Stats until they are back", "index.html", {}, async (page) => {
  await statsPage(page);
  const hide = (hidden) => page.evaluate((h) => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => h });
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
  await hide(true);
  let left = await count(page, "pc_stats");
  await pass(page, 20000);
  assert.equal(await count(page, "pc_stats"), left);
  assert.match(await page.textContent("#st-live"), /^Old, from \d\d:\d\d:\d\d$/);
  await hide(false);
  await pass(page, 1000);
  assert.ok(await count(page, "pc_stats") > left);
  assert.equal(await page.textContent("#st-live"), "Live");

  // The web view says nothing, the answer does: one look, then none.
  await page.evaluate(() => { window.__mock.look = { seen: false, stats: null }; });
  await pass(page, 2000);
  left = await count(page, "pc_stats");
  await pass(page, 20000);
  assert.equal(await count(page, "pc_stats"), left);
  assert.match(await page.textContent("#st-live"), /^Old/);
  await giveStats(page, {});
  await emit(page, "stats-look");
  await pass(page, 1000);
  assert.ok(await count(page, "pc_stats") > left);
  assert.equal(await page.textContent("#st-live"), "Live");

  // Back while the answer "not seen" is on its way.
  await page.evaluate(() => {
    window.__mock.look = () => {
      window.__mock.look = { seen: true, stats: window.__mock.calm };
      window.__mock.emit("stats-look", null);
      return { seen: false, stats: null };
    };
  });
  await pass(page, 3000);
  assert.equal(await page.textContent("#st-live"), "Live");

  // The word is for the page Stats alone.
  await page.click('[data-page="general"]');
  await settle(page);
  left = await count(page, "pc_stats");
  await emit(page, "stats-look");
  await pass(page, 3000);
  assert.equal(await count(page, "pc_stats"), left);
});

test("one reading of Stats at a time, and a late one makes the page old", "index.html", {}, async (page) => {
  await statsPage(page);
  await page.evaluate(() => { window.__mock.slow.pc_stats = [6000]; });
  await pass(page, 1500);
  const asked = await count(page, "pc_stats");
  await pass(page, 3500);
  assert.equal(await count(page, "pc_stats"), asked);
  assert.match(await page.textContent("#st-live"), /^Old/);
  // Left and back meanwhile: still the same one.
  await page.click('[data-page="general"]');
  await page.click('[data-page="stats"]');
  await settle(page);
  assert.equal(await count(page, "pc_stats"), asked);
  await pass(page, 3000);
  assert.equal(await page.textContent("#st-live"), "Live");
});

test("the lines of Stats hold one minute, whatever the readings' pace", "index.html", {}, async (page) => {
  await statsPage(page);
  await pass(page, 30000);
  const [[from, to]] = await spans(page, "Processor");
  assert.ok(from > 40 && from < 60, "half a minute is half the width: " + from);
  assert.equal(to, 100);
  await pass(page, 60000);
  assert.deepEqual(await spans(page, "Processor"), [[0, 100]]);
  // A slow PC: far fewer readings, the same minute.
  await page.evaluate(() => { window.__mock.slow.pc_stats = Array(40).fill(2500); });
  await pass(page, 70000);
  assert.deepEqual(await spans(page, "Processor"), [[0, 100]]);
  const points = await cardOf(page, "Processor").locator(".line").getAttribute("d");
  assert.ok(points.split("L").length < 40, points.split("L").length + " points");
});

test("a pause and a missing value are gaps in the lines of Stats", "index.html", {}, async (page) => {
  await statsPage(page);
  await pass(page, 10000);
  await page.click('[data-page="general"]');
  await pass(page, 10000);
  await page.click('[data-page="stats"]');
  await pass(page, 10000);
  assert.equal((await spans(page, "Processor")).length, 2);
  await giveStats(page, { cpu_percent: null });
  await pass(page, 5000);
  assert.equal(await cardOf(page, "Processor").locator(".ring b").textContent(), "\u2014");
  assert.ok(!(await cardOf(page, "Processor").locator(".graph i").isVisible()));
  const [, last] = await spans(page, "Processor");
  assert.ok(last[1] < 97, "nothing is drawn where nothing was told: " + last[1]);
  await giveStats(page, {});
  await pass(page, 5000);
  assert.equal((await spans(page, "Processor")).length, 3);
  assert.equal((await spans(page, "Memory")).length, 2);
});

test("a reading of Stats that fails is said, and tried again", "index.html", {}, async (page) => {
  await page.evaluate(() => { window.__mock.fail.pc_stats = "no"; });
  await statsPage(page);
  assert.equal(await page.textContent("#st-word"), "Could not read this PC.");
  assert.ok(!(await visible(page, "#st-live")));
  await page.evaluate(() => { window.__mock.fail = {}; });
  await pass(page, 2500);
  assert.ok(!(await visible(page, "#st-word")));
  assert.equal(await page.textContent("#st-live"), "Live");
  await page.evaluate(() => { window.__mock.look = { seen: true, stats: null }; });
  await pass(page, 1500);
  assert.equal(await page.textContent("#st-word"), "Could not read this PC.");
  assert.match(await page.textContent("#st-live"), /^Old/);
});

test("Stats shows every part this PC has, and only those", "index.html", {}, async (page) => {
  await statsPage(page);
  assert.deepEqual(await cardTitles(page), ["Processor", "Graphics", "Memory", "Temperature", "Network", "Disks"]);
  const text = async (title) => (await cardOf(page, title).innerText()).split("\n").filter(Boolean);
  assert.deepEqual(await text("Processor"), ["12%", "Processor", "3.8 GHz \u00b7 46 \u00b0C"]);
  assert.deepEqual(await text("Graphics"), ["41%", "Graphics", "58 \u00b0C \u00b7 3 of 12 GB"]);
  assert.deepEqual(await text("Temperature"), ["Temperature", "CPU 46 \u00b0C", "Graphics 58 \u00b0C"]);
  assert.deepEqual(await text("Network"), ["Network", "up to 5 MB/s", "\u2193 2.1 MB/s", "\u2191 0.3 MB/s"]);
  assert.match(await page.textContent(".st-foot"), /Uptime 5 h 12 min\.$/);

  const gpu = (name, percent, celsius) => ({ name, percent, celsius, memory: null });
  await giveStats(page, { gpus: [gpu("Same <b>card</b>", 90, 60), gpu("Same <b>card</b>", 2, null)] });
  await pass(page, 1500);
  assert.deepEqual((await cardTitles(page)).slice(0, 4), ["Processor", "Graphics 1", "Graphics 2", "Memory"]);
  assert.deepEqual(await text("Graphics 1"), ["90%", "Graphics 1", "Same <b>card</b>", "60 \u00b0C \u00b7 memory not available"]);
  assert.deepEqual(await text("Graphics 2"),
    ["2%", "Graphics 2", "Same <b>card</b>", "Temperature not available \u00b7 memory not available"]);

  // No graphics card, no temperature, no network, one drive that does not tell its space.
  await giveStats(page, { gpus: [], gpu_name: null, gpu_percent: null, gpu_celsius: null, cpu_celsius: null, net_down: null,
    net_up: null, disks: [{ name: "C:", space: null }] });
  await pass(page, 65000);
  assert.deepEqual(await cardTitles(page), ["Processor", "Memory", "Disk"]);
  assert.deepEqual(await text("Processor"), ["12%", "Processor", "3.8 GHz \u00b7 temperature not available"]);
  assert.deepEqual(await text("Disk"), ["Disk", "C:", "Space not available"]);

  const drive = (name) => ({ name, space: { used: 1, total: 2 } });
  await giveStats(page, { disks: ["C:", "D:", "E:", "F:", "G:", "H:"].map(drive) });
  await pass(page, 1500);
  assert.equal(await cardOf(page, "Disks").locator(".disk").count(), 6);
});

test("Stats says hot after three readings in a row, and takes it back three degrees lower", "index.html", {}, async (page) => {
  await statsPage(page);
  const badge = async (title) => {
    const node = cardOf(page, title).locator(".badge");
    return (await node.isVisible()) ? node.textContent() : "";
  };
  // So many answers with that temperature, then none for a while.
  const heat = async (celsius, times) => {
    await page.evaluate(([c, n]) => {
      const { calm } = window.__mock;
      window.__left = n;
      window.__mock.look = () => {
        window.__left -= 1;
        return { seen: true, stats: { ...calm, cpu_celsius: c, gpus: [{ ...calm.gpus[0], celsius: c && c - 2 }] } };
      };
    }, [celsius, times]);
    while (await page.evaluate(() => window.__left) > 0) await page.clock.runFor(100);
    await settle(page);
  };
  await heat(85, 2);
  assert.equal(await badge("Processor"), "");
  await heat(84, 1);
  await heat(85, 2);
  assert.equal(await badge("Processor"), "", "not three in a row");
  await heat(85, 1);
  assert.equal(await badge("Processor"), "Hot, 85 \u00b0C");
  assert.equal(await badge("Graphics"), "Hot, 83 \u00b0C");
  assert.equal(await cardOf(page, "Processor").locator(".detail").textContent(), "3.8 GHz", "said once");
  await heat(83, 4);
  assert.equal(await badge("Processor"), "Hot, 83 \u00b0C", "within the slack");
  await heat(82, 1);
  assert.equal(await badge("Processor"), "");
  await heat(95, 3);
  assert.equal(await badge("Processor"), "Very hot, 95 \u00b0C");
  assert.equal(await badge("Graphics"), "Very hot, 93 \u00b0C");
  await heat(92, 1);
  assert.equal(await badge("Processor"), "Hot, 92 \u00b0C");
  await heat(null, 2);
  assert.equal(await badge("Processor"), "Hot");
  await heat(null, 1);
  assert.equal(await badge("Processor"), "");
});

test("the scale of the network in Stats grows with the most of the minute, and never goes below 1 MB/s", "index.html", {},
  async (page) => {
    await giveStats(page, { net_down: 3000, net_up: 0 });
    await statsPage(page);
    const scale = () => cardOf(page, "Network").locator(".ends span");
    assert.ok(!(await scale().isVisible()));
    const top = await cardOf(page, "Network").locator(".graph i").first().evaluate((dot) => parseFloat(dot.style.top));
    assert.ok(top > 95, "a little noise stays at the bottom: " + top);
    await giveStats(page, { net_down: 48 * 1024 * 1024, net_up: 0 });
    await pass(page, 1500);
    assert.equal(await scale().textContent(), "up to 50 MB/s");
    await giveStats(page, { net_down: 0, net_up: 0 });
    await pass(page, 30000);
    assert.equal(await scale().textContent(), "up to 50 MB/s");
    await pass(page, 35000);
    assert.ok(!(await scale().isVisible()));
  });

test("a graph of Stats is drawn once for a reading, and nothing moves between", "index.html", {}, async (page) => {
  await statsPage(page);
  await page.evaluate(() => {
    window.__drawn = 0;
    new MutationObserver((all) => { window.__drawn += all.length; })
      .observe(document.querySelector(".graph .line"), { attributes: true, attributeFilter: ["d"] });
    window.__mock.calls.length = 0;
  });
  await pass(page, 10000);
  assert.equal(await page.evaluate(() => window.__drawn), await count(page, "pc_stats"));
  assert.equal(await page.evaluate(() => document.getAnimations().length), 0);
});

test("the page Stats has nothing wider than the window, and says its graphs in words", "index.html",
  { viewport: { width: 680, height: 440 } }, async (page) => {
    const gpus = [1, 2].map(() => ({ name: "A graphics card with a name that goes on and on and on", percent: 100, celsius: 99 }));
    await giveStats(page, { cpu_percent: 100, cpu_celsius: 101, gpus, net_down: 1200 * 1024 * 1024 });
    await statsPage(page);
    await pass(page, 3000);
    for (const width of [680, 780, 1200]) {
      await page.setViewportSize({ width, height: 600 });
      assert.ok(await page.$eval(".main", (m) => m.scrollWidth <= m.clientWidth), "at " + width);
      const cut = await page.$$eval(".sc h2, .sc b, .sc .detail, .badge, .legend span", (all) =>
        all.filter((x) => x.scrollWidth > x.clientWidth + 1 && getComputedStyle(x).display !== "inline").map((x) => x.textContent));
      assert.deepEqual(cut, [], "at " + width);
    }
    assert.ok(await page.getByRole("img", { name: "Last minute, at most 100%", exact: true }).first().isVisible());
    assert.ok(await page.getByRole("group", { name: "Processor", exact: true }).isVisible());
  });

/* ---------- phone sound ---------- */

test("Reconnect is offered while connected and asks for it", "index.html", {}, async (page) => {
  await page.click('[data-page="audio"]');
  await page.click("#reconnect");
  assert.equal(await count(page, "reconnect_now"), 1);
  await page.evaluate(() => {
    const s = window.__mock.state();
    s.status = { kind: "waiting", text: "Not connected", hint: null, attempt: 1, last_failure: "timed_out" };
    window.__mock.emit("state", s);
  });
  await settle(page);
  assert.ok(!(await visible(page, "#reconnect")));
});

const audioPage = (page) => page.click('[data-page="audio"]');
const sent = async (page) => (await calls(page, "phone_sound_do")).map((c) => c.action);

test("no phone that can be controlled: no Phone sound row", "index.html", {}, async (page) => {
  await audioPage(page);
  assert.ok(!(await visible(page, "#sound")));
});

test("Phone sound buttons and slider send what was pressed", "index.html", { config: { sound: {} } }, async (page) => {
  await audioPage(page);
  assert.ok(await visible(page, "#sound"));
  assert.equal(await page.textContent("#snd-text"), "Playing");
  assert.equal(await page.textContent("#snd-name"), "Galaxy S23 Ultra");
  assert.equal(await page.inputValue("#snd-vol"), "40");
  for (const b of ["#snd-prev", "#snd-play", "#snd-next", "#snd-mute"]) await page.click(b);
  await page.fill("#snd-vol", "65");
  await settle(page);
  assert.deepEqual(await sent(page), [
    { do: "previous" }, { do: "play_pause" }, { do: "next" }, { do: "set_muted", muted: true },
    { do: "set_volume", percent: 65 },
  ]);
  assert.ok((await calls(page, "phone_sound_do")).every((c) => c.id === "p1"), "and to the one that is shown");
  // Shown at once, before the phone has said so.
  assert.equal(await page.getAttribute("#snd-mute", "aria-pressed"), "true");
  assert.equal(await page.textContent("#snd-pct"), "65%");
});

test("what the phone reports is shown, and a phone that is away is quiet", "index.html",
  { config: { sound: {} } }, async (page) => {
    await audioPage(page);
    await page.evaluate(() => window.__mock.setSound({ playing: false, volume: 15, muted: true }));
    await emit(page, "phone-sound");
    assert.equal(await page.textContent("#snd-text"), "Paused");
    assert.equal(await page.inputValue("#snd-vol"), "15");
    assert.equal(await page.getAttribute("#snd-mute", "aria-label"), "Unmute");

    await page.evaluate(() => window.__mock.setSound({ connected: false, playing: null, volume: null, muted: null }));
    await emit(page, "phone-sound");
    assert.equal(await page.textContent("#snd-text"), "Not connected");
    for (const b of ["#snd-prev", "#snd-play", "#snd-next", "#snd-mute", "#snd-vol"]) {
      assert.ok(await page.isDisabled(b), b);
    }
    assert.equal(await page.textContent("#snd-pct"), "");

    await page.evaluate(() => window.__mock.setSound(null));
    await emit(page, "phone-sound");
    assert.ok(!(await visible(page, "#sound")));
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

// One step of a transfer with ten pages of rows loaded.
async function step(browser) {
  const page = await open(browser, "popup.html", { config: { scenario: "big" } });
  for (let n = 80; n <= 400; n += 40) {
    await page.$eval("#list", (l) => { l.scrollTop = l.scrollHeight; });
    await page.waitForFunction((want) => document.querySelectorAll(".row").length === want, n);
  }
  await page.$eval("#list", (l) => { l.scrollTop = 0; });
  const times = [];
  for (let i = 1; i <= 10; i++) {
    times.push(await page.evaluate(async (done) => {
      const item = window.__mock.history[2];
      Object.assign(item, { away: true, transfer: { state: "moving", done, total: 10 } });
      const line = () => document.querySelector(".row:nth-child(3) .m").textContent;
      const start = performance.now();
      window.__mock.emit("history-changed", {});
      while (line() !== "Transferring " + done * 10 + "%") await new Promise((r) => setTimeout(r, 1));
      document.body.getBoundingClientRect(); // count the layout too
      return performance.now() - start;
    }, i));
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
  const moved = await step(browser);
  if (moved.worst >= 150) failed += 1;
  console.log((moved.worst < 150 ? "ok    " : "FAIL  ") + "400 rows: one transfer step, median " +
    moved.median.toFixed(0) + " ms, worst " + moved.worst.toFixed(0) + " ms (limit 150)");
  await browser.close();
  console.log(failed ? failed + " failed" : "all " + (tests.length + 2) + " passed");
  process.exit(failed ? 1 : 0);
})();
