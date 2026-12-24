"use strict";
// The clipboard popup. The history lives in the Rust part; this shows one page at a
// time and sends choices back. Copied data is only ever set with textContent.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);

  const PAGE = 40;
  const REVEAL_MS = 5000;
  const SVG = "http://www.w3.org/2000/svg";

  const q = $("q");
  const list = $("list");

  let tab = "history";
  let items = [];
  let total = 0;
  let problem = null;
  let loaded = false;
  let focusId = null; // the row the keyboard is on
  let armed = false; // moved there with the arrows, so Space and Delete mean the row
  let ticks = []; // ids in the order they were ticked
  let adding = false;
  let generation = 0; // answers to older questions are dropped
  let hiddenCount = 0; // goes up whenever shown passwords must go
  let freshDue = false; // a new list is wanted and has not arrived yet
  let fetchingMore = null;
  let pending = Promise.resolve(); // the list being loaded, so keys act on what is shown
  let toastTimer = 0;
  let pasting = false;
  const revealed = new Map(); // id -> { text, timer }
  const rows = new Map(); // id -> element

  /* ---------- small helpers ---------- */

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function icon(name, size) {
    const svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("width", size);
    svg.setAttribute("height", size);
    const use = document.createElementNS(SVG, "use");
    use.setAttribute("href", "#i-" + name);
    svg.append(use);
    return svg;
  }

  // Text with the search words marked. A match far to the right is brought into view.
  function marked(text) {
    const out = document.createDocumentFragment();
    const needle = q.value.toLowerCase();
    const hay = text.toLowerCase();
    // Lower-casing can change the length of a few letters; then positions would not fit.
    if (!needle || hay.length !== text.length) {
      out.append(text);
      return out;
    }
    let at = hay.indexOf(needle);
    let done = 0;
    if (at > 30) {
      done = at - 16;
      out.append("\u2026");
    }
    while (at >= 0) {
      out.append(text.slice(done, at), el("mark", "", text.slice(at, at + needle.length)));
      done = at + needle.length;
      at = hay.indexOf(needle, done);
    }
    out.append(text.slice(done));
    return out;
  }

  function bytes(n) {
    if (n < 1024) return n + " B";
    const units = ["KB", "MB", "GB", "TB"];
    let i = -1;
    do {
      n /= 1024;
      i += 1;
    } while (n >= 1024 && i < units.length - 1);
    return (n < 10 ? Math.round(n * 10) / 10 : Math.round(n)) + " " + units[i];
  }

  function ago(ms) {
    const now = Date.now();
    const minutes = Math.floor((now - ms) / 60000);
    if (minutes < 1) return "just now";
    if (minutes < 60) return minutes + " min ago";
    const midnight = (t) => new Date(t).setHours(0, 0, 0, 0);
    const days = Math.round((midnight(now) - midnight(ms)) / 86400000);
    if (days === 0 || minutes < 6 * 60) return Math.floor(minutes / 60) + " h ago";
    if (days === 1) return "yesterday";
    if (days < 7) return days + " days ago";
    const sameYear = new Date(ms).getFullYear() === new Date(now).getFullYear();
    return new Date(ms).toLocaleDateString("en-GB",
      { day: "numeric", month: "short", year: sameYear ? undefined : "numeric" });
  }

  function meta(item) {
    const parts = [ago(item.copied_ms)];
    if (item.kind !== "text") {
      if (item.file_count > 1) parts.push(item.file_count + " files");
      const n = item.file_count ? item.file_bytes : item.size;
      if (n) parts.push(bytes(n));
      if (tab === "history" && item.days_left !== null && !item.saved) {
        const d = item.days_left;
        parts.push(d <= 0 ? "goes today" : d === 1 ? "1 day left" : d + " days left");
      }
    }
    return parts.join(" \u00b7 ");
  }

  function name(item) {
    if (item.preview) return item.preview;
    if (item.kind === "photo" && item.width) return "Image " + item.width + " \u00d7 " + item.height;
    return item.kind === "text" ? "Blank text" : "Item";
  }

  function toast(text, isError) {
    clearTimeout(toastTimer);
    $("toast").textContent = text;
    $("toast").classList.toggle("err", !!isError);
    $("toast").hidden = !text;
    if (text) toastTimer = setTimeout(() => { $("toast").hidden = true; }, 4000);
  }

  const fail = (e) => toast(String(e), true);

  /* ---------- rows ---------- */

  function button(className, iconName, label, onClick) {
    const b = el("button", "btn " + className);
    b.type = "button";
    b.tabIndex = -1;
    b.append(icon(iconName, 15), label);
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      onClick(b);
    });
    return b;
  }

  function buildRow(item) {
    const row = el("div", "row");
    row.setAttribute("role", "option");
    row.id = "r-" + item.id;
    row.dataset.id = item.id;

    const tick = el("button", "ck");
    tick.type = "button";
    tick.tabIndex = -1;
    tick.setAttribute("role", "checkbox");
    tick.setAttribute("aria-label", "Tick");
    tick.append(icon("check", 14));
    tick.addEventListener("click", (e) => {
      e.stopPropagation();
      toggleTick(item.id);
    });
    row.append(tick);

    if (item.thumb && !item.masked && item.thumb.startsWith("data:image/png;base64,")) {
      const img = el("img", "thumb");
      img.alt = "";
      img.src = item.thumb;
      row.append(img);
    } else {
      const lead = el("div", "ic");
      const kind = tab === "saved" ? "pin" : item.private ? "key"
        : { text: "text", photo: "image", video: "video", file: "file" }[item.kind] || "file";
      lead.append(icon(kind, 22));
      row.append(lead);
    }

    const secret = revealed.get(item.id);
    const hidden = item.masked && !secret;
    const content = () => {
      if (secret) return document.createTextNode(secret.text.slice(0, 300).replace(/\s+/g, " "));
      if (hidden) return el("span", "dots", "\u2022".repeat(12));
      return marked(name(item));
    };

    const body = el("div", "b");
    const title = el("div", "t");
    const line = el("div", "m");
    const main = el("span", "tt");
    // A saved text with a name shows the name first and the text under it.
    if (tab === "saved" && item.title) {
      main.append(marked(item.title));
      line.append(content());
    } else {
      main.append(content());
      line.textContent = meta(item);
    }
    title.append(main);
    if (item.private) title.append(el("span", "tag", "Password"));
    body.append(title, line);
    row.append(body);

    if (item.masked && item.kind !== "photo") {
      row.classList.add("has-act");
      if (!secret) row.append(button("show", "eye", "Show", () => reveal(item.id)));
    } else if (item.kind === "photo" && !item.file_count && !item.masked) {
      row.classList.add("has-act");
      row.append(button("save", "save", "Save", (b) => saveImage(item.id, b)));
    } else if (item.kind === "text" && !item.saved && tab === "history") {
      row.classList.add("can-pin");
      row.append(button("pin", "pin", "Save text", () => pin(item.id)));
    }

    row.append(el("span", "key enter", "Enter"), el("span", "n"));
    row.addEventListener("click", () => paste([item.id], false));
    mark(row, item.id);
    return row;
  }

  // The parts of a row that change without building it again.
  function mark(row, id) {
    const place = ticks.indexOf(id);
    row.classList.toggle("sel", place >= 0);
    row.classList.toggle("focus", id === focusId);
    row.setAttribute("aria-selected", String(place >= 0));
    row.querySelector(".ck").setAttribute("aria-checked", String(place >= 0));
    row.querySelector(".n").textContent = place >= 0 ? String(place + 1) : "";
  }

  function rebuild(id) {
    const item = items.find((x) => x.id === id);
    const old = rows.get(id);
    if (!item || !old) return;
    const row = buildRow(item);
    rows.set(id, row);
    old.replaceWith(row);
  }

  function append(more) {
    const out = document.createDocumentFragment();
    for (const item of more) {
      const row = buildRow(item);
      rows.set(item.id, row);
      out.append(row);
    }
    list.append(out);
  }

  /* ---------- the parts around the rows ---------- */

  function emptyState() {
    if (problem === "locked") {
      return ["lock", "Your history is locked", "It cannot be opened with this Windows sign-in, so nothing new is kept. " +
        "Starting a new history keeps the old one aside. Nothing is deleted."];
    }
    if (problem === "failed") {
      return ["lock", "The history cannot be opened", "Check that the disk is not full, then open the clipboard again."];
    }
    if (q.value) {
      return ["search", "No matches", "Nothing in " + (tab === "saved" ? "Saved" : "History") +
        " matches \u201c" + q.value + "\u201d."];
    }
    if (tab === "saved") {
      return ["pin", "No saved texts", "Keep a text you use often here, such as an address. Saved texts are never cleaned."];
    }
    return ["clipboard", "Nothing copied yet", "Text, pictures and files you copy show up here."];
  }

  function refresh() {
    const locked = problem === "locked";
    const empty = loaded && !adding && items.length === 0;
    $("searchbar").hidden = locked;
    $("tabs").hidden = locked;
    for (const b of $("tabs").children) b.setAttribute("aria-selected", String(b.dataset.tab === tab));

    const banner = problem === "damaged" ? "Some items could not be read. The damaged files were copied aside."
      : problem === "failed" && items.length ? "Something went wrong with the history on disk." : "";
    $("banner").textContent = banner;
    $("banner").hidden = !banner || adding;
    $("saved-note").hidden = tab !== "saved" || adding || items.length === 0;

    list.hidden = adding || empty;
    list.classList.toggle("ticking", ticks.length > 0);
    $("add").hidden = !adding;
    $("empty").hidden = !empty;
    if (empty) {
      const [iconName, title, text] = emptyState();
      $("empty-icon").setAttribute("href", "#i-" + iconName);
      $("empty-title").textContent = title;
      $("empty-text").textContent = text;
    }
    $("fresh").hidden = !locked;

    const picked = ticks.length > 0 && !adding && !locked;
    $("picked").hidden = !picked;
    $("paste").textContent = ticks.length === 1 ? "Paste 1 item" : "Paste " + ticks.length + " together";
    const adder = !adding && tab === "saved" && !locked && problem !== "failed";
    $("adder").hidden = !adder;
    const hint = !picked && !adder && !adding && items.length > 0;
    $("hint-keys").hidden = !hint || focusId === null;
    $("hint-mouse").hidden = !hint || focusId !== null;
    $("hint-space").hidden = !(armed || !q.value);

    if (focusId !== null && rows.has(focusId)) q.setAttribute("aria-activedescendant", "r-" + focusId);
    else q.removeAttribute("aria-activedescendant");
  }

  /* ---------- loading ---------- */

  const ask = (offset, limit) => invoke("clip_list", { tab, query: q.value, offset, limit });

  // The first row in view and how far it is from the top of the list.
  function anchor() {
    if (list.scrollTop <= 0) return null;
    const top = list.getBoundingClientRect().top;
    for (const [id, row] of rows) {
      const box = row.getBoundingClientRect();
      if (box.bottom > top) return { id, offset: box.top - top };
    }
    return null;
  }

  // keep: the same list again (something changed), so stay where the person is.
  async function fetchList(keep) {
    const mine = ++generation;
    fetchingMore = null;
    let page;
    try {
      page = await ask(0, keep ? Math.max(items.length, PAGE) : PAGE);
    } catch (e) {
      page = { items: [], total: 0, problem: "failed" };
    }
    if (mine !== generation) return;
    const at = keep ? anchor() : null;
    const scroll = keep ? list.scrollTop : 0;
    const index = items.findIndex((x) => x.id === focusId);
    items = page.items;
    total = page.total;
    problem = page.problem;
    loaded = true;
    freshDue = false;
    if (keep && focusId !== null) {
      if (!items.some((x) => x.id === focusId)) {
        const next = items[Math.min(Math.max(index, 0), items.length - 1)];
        focusId = next ? next.id : null;
      }
    } else if (!keep) {
      // While searching, show which row Enter would paste.
      focusId = q.value && items.length ? items[0].id : null;
      armed = false;
    }
    rows.clear();
    list.textContent = "";
    append(items);
    refresh();
    list.scrollTop = scroll;
    if (at && rows.has(at.id)) {
      list.scrollTop += rows.get(at.id).getBoundingClientRect().top - list.getBoundingClientRect().top - at.offset;
    }
  }

  function load(keep) {
    // A reload must not turn a search or a new tab that is still loading into a reload.
    if (!keep) freshDue = true;
    pending = fetchList(!freshDue);
    return pending;
  }

  function loadMore() {
    if (fetchingMore) return fetchingMore;
    if (items.length >= total) return Promise.resolve();
    const mine = generation;
    const work = (async () => {
      let page;
      try {
        page = await ask(items.length, PAGE);
      } catch (e) {
        fail(e);
        return;
      }
      if (mine !== generation) return;
      const more = page.items.filter((x) => !rows.has(x.id));
      items = items.concat(more);
      total = more.length ? page.total : items.length;
      append(more);
      refresh();
    })();
    fetchingMore = work;
    work.finally(() => { if (fetchingMore === work) fetchingMore = null; });
    return work;
  }

  function nearEnd() {
    if (!list.hidden && list.scrollHeight - list.scrollTop - list.clientHeight < 300) loadMore();
  }

  /* ---------- actions ---------- */

  function setFocus(id) {
    const old = focusId;
    focusId = id;
    for (const x of [old, id]) {
      if (x !== null && rows.has(x)) mark(rows.get(x), x);
    }
    refresh();
    if (id !== null && rows.has(id)) {
      if (items[0].id === id) list.scrollTop = 0;
      else rows.get(id).scrollIntoView({ block: "nearest" });
    }
  }

  async function move(step) {
    await pending;
    if (!items.length) return;
    armed = true;
    let index = items.findIndex((x) => x.id === focusId);
    if (index < 0) index = 0;
    else {
      index += step;
      if (index >= items.length) await loadMore();
      index = Math.max(0, Math.min(index, items.length - 1));
    }
    setFocus(items[index].id);
    nearEnd();
  }

  function toggleTick(id) {
    const place = ticks.indexOf(id);
    if (place >= 0) ticks.splice(place, 1);
    else ticks.push(id);
    for (const [other, row] of rows) {
      if (other === id || ticks.includes(other)) mark(row, other);
    }
    refresh();
  }

  async function paste(ids, plain) {
    if (!ids.length || pasting) return;
    pasting = true;
    hideSecrets();
    try {
      await invoke("clip_paste", { ids, plain });
    } catch (e) {
      fail(e);
    }
    pasting = false;
  }

  async function remove(id) {
    const index = items.findIndex((x) => x.id === id);
    if (index < 0) return;
    try {
      await invoke("clip_remove", { id, tab });
    } catch (e) {
      fail(e);
      return;
    }
    ticks = ticks.filter((x) => x !== id);
    const at = items.findIndex((x) => x.id === id); // a reload may have got there first
    if (at >= 0) {
      items.splice(at, 1);
      total -= 1;
    }
    if (rows.has(id)) rows.get(id).remove();
    rows.delete(id);
    if (focusId === id) {
      const next = items[Math.min(index, items.length - 1)];
      focusId = next ? next.id : null;
    }
    for (const [other, row] of rows) mark(row, other);
    refresh();
    nearEnd();
  }

  function unreveal(id) {
    const secret = revealed.get(id);
    if (!secret) return;
    clearTimeout(secret.timer);
    revealed.delete(id);
    rebuild(id);
  }

  function hideSecrets() {
    hiddenCount += 1;
    for (const id of [...revealed.keys()]) unreveal(id);
  }

  async function reveal(id) {
    const mine = hiddenCount;
    let text;
    try {
      text = await invoke("clip_reveal", { id });
    } catch (e) {
      fail(e);
      return;
    }
    // Not if the popup was closed or left while waiting.
    if (mine !== hiddenCount) return;
    if (revealed.has(id)) clearTimeout(revealed.get(id).timer);
    revealed.set(id, { text, timer: setTimeout(() => unreveal(id), REVEAL_MS) });
    rebuild(id);
  }

  async function pin(id) {
    try {
      await invoke("clip_pin", { id });
    } catch (e) {
      fail(e);
      return;
    }
    const item = items.find((x) => x.id === id);
    if (item) item.saved = true;
    rebuild(id);
    toast("Kept in Saved.");
  }

  async function saveImage(id, b) {
    b.disabled = true;
    try {
      const where = await invoke("clip_save_image", { id });
      toast("Saved to " + where);
    } catch (e) {
      fail(e);
    }
    b.disabled = false;
  }

  function switchTab(next) {
    if (next === tab && !adding) return;
    tab = next;
    adding = false;
    loaded = false;
    hideSecrets();
    items = [];
    total = 0;
    rows.clear();
    list.textContent = "";
    focusId = null;
    armed = false;
    refresh();
    q.focus();
    load(false);
  }

  function showAdd(on) {
    adding = on;
    $("add").reset();
    $("add-save").disabled = true;
    refresh();
    (on ? $("add-title") : q).focus();
  }

  async function saveNew() {
    const text = $("add-text").value;
    if (!text.trim() || $("add-save").disabled) return;
    $("add-save").disabled = true;
    try {
      await invoke("clip_add_saved", { title: $("add-title").value.trim(), text });
    } catch (e) {
      $("add-save").disabled = false;
      fail(e);
      return;
    }
    showAdd(false);
    await load(false);
  }

  /* ---------- opening ---------- */

  // Tell Rust the page is drawn, so it can show the window. A hidden window may hold
  // animation frames back, so a short timer is the fallback.
  function ready() {
    let told = false;
    const tell = () => {
      if (told) return;
      told = true;
      invoke("popup_ready").catch(() => {});
    };
    requestAnimationFrame(() => requestAnimationFrame(tell));
    setTimeout(tell, 100);
  }

  async function open() {
    hideSecrets();
    toast("");
    q.value = "";
    tab = "history";
    ticks = [];
    adding = false;
    focusId = null;
    armed = false;
    pasting = false;
    $("add").reset();
    list.scrollTop = 0;
    await load(false);
    list.scrollTop = 0;
    q.focus();
    ready();
  }

  function hide() {
    hideSecrets();
    invoke("popup_hide").catch(fail);
  }

  /* ---------- keys and mouse ---------- */

  async function onKey(e) {
    if (e.isComposing) return;
    if (e.key === "Escape") {
      e.preventDefault();
      if (adding) showAdd(false);
      else hide();
      return;
    }
    if (adding) {
      if (e.key === "Enter" && e.ctrlKey) {
        e.preventDefault();
        saveNew();
      } else if (e.key === "Enter" && e.target === $("add-title")) {
        e.preventDefault();
        $("add-text").focus();
      }
      return;
    }
    if (problem === "locked") return; // Tab must reach the button
    const onButton = e.target.closest("button") !== null;

    if (e.key === "Tab") {
      e.preventDefault();
      switchTab(tab === "history" ? "saved" : "history");
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      move(e.key === "ArrowDown" ? 1 : -1);
    } else if (e.key === "Enter" && !onButton) {
      e.preventDefault();
      if (e.repeat) return;
      const plain = e.shiftKey;
      await pending;
      const id = focusId !== null ? focusId : items.length ? items[0].id : null;
      paste(ticks.length ? ticks.slice() : id === null ? [] : [id], plain);
    } else if (e.key === " " && !e.ctrlKey && !e.altKey && !onButton) {
      // With words in the search box a space is just a space, unless on the list.
      if (q.value && !armed && e.target === q) return;
      e.preventDefault();
      if (e.repeat) return;
      await pending;
      if (!items.length) return;
      armed = true;
      if (focusId === null) setFocus(items[0].id);
      toggleTick(focusId);
    } else if (e.key === "Delete") {
      const textAhead = e.target === q && (q.selectionStart < q.value.length);
      if (focusId === null || (textAhead && !armed)) return;
      e.preventDefault();
      if (e.repeat) return;
      await pending;
      if (focusId !== null) remove(focusId);
    } else if (e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey && e.target !== q && e.key !== " ") {
      q.focus(); // typing searches
    } else if (e.key === "ArrowLeft" || e.key === "ArrowRight" || e.key === "Home" || e.key === "End") {
      q.focus();
    }
  }

  document.addEventListener("keydown", onKey);
  document.addEventListener("contextmenu", (e) => {
    if (!e.target.closest("input, textarea")) e.preventDefault();
  });
  // Clicks leave the focus in the search box (the list itself keeps its scroll bar).
  document.addEventListener("mousedown", (e) => {
    if (e.target !== list && !e.target.closest("input, textarea, label")) e.preventDefault();
  });
  q.addEventListener("input", () => {
    armed = false;
    load(false);
  });
  list.addEventListener("scroll", nearEnd, { passive: true });
  for (const b of $("tabs").children) b.addEventListener("click", () => switchTab(b.dataset.tab));
  $("plain").addEventListener("click", () => paste(ticks.slice(), true));
  $("paste").addEventListener("click", () => paste(ticks.slice(), false));
  $("add-open").addEventListener("click", () => showAdd(true));
  $("add-cancel").addEventListener("click", () => showAdd(false));
  $("add-text").addEventListener("input", () => { $("add-save").disabled = !$("add-text").value.trim(); });
  $("add").addEventListener("submit", (e) => {
    e.preventDefault();
    saveNew();
  });
  $("fresh").addEventListener("click", async () => {
    try {
      await invoke("clip_start_fresh");
    } catch (e) {
      fail(e);
      return;
    }
    await open();
  });
  // Nothing shown with Show stays on screen once the popup is left.
  window.addEventListener("blur", hideSecrets);
  window.addEventListener("focus", () => { if (!adding) q.focus(); });

  (async () => {
    await listen("popup-open", open);
    // Shown again: the page was reset when it was hidden; take in what was copied since.
    await listen("popup-show", async () => {
      q.focus();
      await load(true);
      ready();
    });
    await listen("history-changed", () => {
      if (!document.hidden) load(true);
    });
    await open();
  })().catch(fail);
})();
