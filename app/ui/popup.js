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
  const tabButtons = $("tabs").querySelectorAll("button");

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
  // Enter in this showing of the popup: seen at all, and only as one "still down".
  let enterSeen = false;
  let lone = false;
  let sync = null; // { on, paired, connected, names }, from the last list
  let chipSays = ""; // all of what the chip stands for, also where it is shortened
  let reloading = null; // the reloads asked for by changes, one at a time
  let again = false; // something changed while one was on its way
  const away = new Set(); // ids whose content is still on the phone, as last heard
  const sending = new Set(); // transfer commands that have not been answered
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

  // Copied sizes. A list of files counts its files; anything else counts itself.
  function sizes(item, parts) {
    if (item.file_count > 1) parts.push(item.file_count + " files");
    const n = item.file_count ? item.file_bytes : item.size;
    if (n) parts.push(bytes(n));
  }

  function meta(item) {
    const parts = [];
    if (item.away) {
      parts.push(item.home ? "On " + item.home : "On phone");
      // No time here, as in the design: with the Transfer button it did not fit.
      sizes(item, parts);
      return parts.join(" \u00b7 ");
    }
    if (item.from || item.from_phone || (sync && sync.paired)) {
      parts.push(item.from || (item.from_phone ? "Phone" : "PC"));
    }
    parts.push(ago(item.copied_ms));
    if (item.kind !== "text") {
      sizes(item, parts);
      if (tab === "history" && item.days_left !== null && !item.saved) {
        const d = item.days_left;
        parts.push(d <= 0 ? "goes today" : d === 1 ? "1 day left" : d + " days left");
      }
    }
    return parts.join(" \u00b7 ");
  }

  /* ---------- items still on the phone ---------- */

  const moving = (item) => (item.away && item.transfer ? item.transfer.state : null);

  // Whether it is on its way: then it is stopped, not asked for.
  const under = (item) => moving(item) === "waiting" || moving(item) === "moving";

  // Why it cannot be asked for now, or "": the device that has it is known and is away.
  const gone = (item) =>
    (item.away && item.home && !item.home_there && !under(item) ? item.home + " is not connected" : "");

  function percent(t) {
    return t.total > 0 ? Math.max(0, Math.min(100, Math.floor((t.done * 100) / t.total))) : 0;
  }

  // The second line of a row.
  function status(item) {
    const state = moving(item);
    if (state === "waiting") return "Waiting for " + (item.home || "phone") + "\u2026";
    if (state === "moving") return "Transferring " + percent(item.transfer) + "%";
    if (state === "failed") return "Transfer failed";
    return meta(item);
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
      onClick(b, e);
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
    if (tab === "saved" && item.title && !item.away) {
      main.append(marked(item.title));
      line.append(content());
    } else {
      main.append(content());
      row.status = line;
    }
    title.append(main);
    if (item.private) title.append(el("span", "tag", "Password"));
    body.append(title, line);
    const state = moving(item);
    if (state === "waiting" || state === "moving") {
      row.bar = el("div", "prog");
      row.bar.setAttribute("aria-hidden", "true");
      row.bar.append(el("i"));
      body.append(row.bar);
    }
    if (state === "failed") line.classList.add("bad");
    row.append(body);

    if (item.away) {
      // Nothing else can be done with it until it is here.
      row.classList.add("has-act");
      // The second click of a double click on Transfer lands here; it is not a cancel.
      const b = under(item) ? button("cancel", "x", "Cancel", (_, e) => { if (e.detail < 2) cancelTransfer(item.id); })
        : state === "failed" ? button("retry", "sync", "Try again", () => transfer(item.id))
          : button("get", "transfer", "Transfer", () => transfer(item.id));
      if (gone(item)) {
        b.disabled = true;
        b.title = gone(item);
      }
      row.append(b);
    } else if (item.masked && item.kind !== "photo") {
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
    update(row, item);
    mark(row, item.id);
    return row;
  }

  // The second line and the progress bar, which change while a row stays the same.
  function update(row, item) {
    row.item = item;
    if (!row.status) return;
    const text = status(item);
    if (row.status.textContent !== text) row.status.textContent = text;
    if (row.bar) {
      row.bar.hidden = item.transfer.state !== "moving";
      row.bar.firstChild.style.width = percent(item.transfer) + "%";
    }
  }

  // Whether a row can stay. Waiting and moving share one, so its Cancel button is not
  // swapped out under the mouse while the numbers change.
  function same(a, b) {
    for (const k in b) {
      if (k !== "transfer" && k !== "home_there" && a[k] !== b[k]) return false;
    }
    if (gone(a) !== gone(b)) return false;
    const shape = (item) => (moving(item) === "waiting" ? "moving" : moving(item));
    return shape(a) === shape(b);
  }

  // The parts of a row that change without building it again.
  function mark(row, id) {
    const place = ticks.indexOf(id);
    row.classList.toggle("sel", place >= 0);
    row.classList.toggle("focus", id === focusId);
    row.setAttribute("aria-selected", String(place >= 0));
    row.querySelector(".ck").setAttribute("aria-checked", String(place >= 0));
    const n = row.querySelector(".n");
    const text = place >= 0 ? String(place + 1) : "";
    if (n.textContent !== text) n.textContent = text;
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

  // The same list again: keep the rows that did not change, so a transfer that moves
  // several times a second does not rebuild the list.
  function patch() {
    const old = new Map(rows);
    rows.clear();
    let next = list.firstElementChild;
    for (const item of items) {
      let row = old.get(item.id);
      if (row && same(row.item, item)) {
        update(row, item);
        mark(row, item.id);
      } else {
        if (row) {
          if (row === next) next = row.nextElementSibling;
          row.remove();
        }
        row = buildRow(item);
      }
      rows.set(item.id, row);
      if (row === next) next = row.nextElementSibling;
      else list.insertBefore(row, next);
    }
    while (next) {
      const gone = next;
      next = next.nextElementSibling;
      gone.remove();
    }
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

  // Which device is there: a tablet is no phone. A name too long for the line loses its middle.
  function sayConnected(names) {
    const said = names.length > 1 ? names.length + " devices connected" : (names[0] || "Device") + " connected";
    const box = $("chip-text");
    if (chipSays === said) return;
    chipSays = said;
    box.textContent = said;
    $("chip").removeAttribute("title");
    if (names.length !== 1) return;
    const letters = Array.from(names[0]);
    for (let keep = letters.length - 1; keep > 1 && box.scrollWidth > box.clientWidth; keep--) {
      const end = Math.floor(keep / 2);
      box.textContent = letters.slice(0, keep - end).join("").trimEnd() + "\u2026" +
        letters.slice(-end).join("").trimStart() + " connected";
      $("chip").title = said;
    }
  }

  function renderSync() {
    const off = !!sync && !sync.on;
    const live = !!sync && sync.on && sync.connected;
    $("chip").hidden = !off && !live;
    $("chip-dot").className = "dot " + (off ? "warn" : "ok");
    if (live) {
      sayConnected(sync.names);
    } else if (chipSays !== (off ? "Sync off" : "")) {
      chipSays = $("chip-text").textContent = off ? "Sync off" : "";
      $("chip").removeAttribute("title");
    }
    $("syncoff").hidden = !off || adding || problem === "locked";
  }

  function refresh() {
    const locked = problem === "locked";
    const empty = loaded && !adding && items.length === 0;
    $("searchbar").hidden = locked;
    $("tabs").hidden = locked;
    for (const b of tabButtons) b.setAttribute("aria-selected", String(b.dataset.tab === tab));
    renderSync();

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

  function note(found) {
    for (const item of found) {
      if (item.away) away.add(item.id);
      else away.delete(item.id);
    }
  }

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
    sync = page.sync || null;
    note(items);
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
    if (keep) {
      patch();
    } else {
      rows.clear();
      list.textContent = "";
      append(items);
    }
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

  // Something changed. Changes can come faster than a long list arrives, so there is
  // one reload at a time, and one more after it if anything changed meanwhile.
  function reload() {
    again = true;
    if (!reloading) {
      reloading = (async () => {
        while (again && !document.hidden) {
          again = false;
          if (fetchingMore) await fetchingMore;
          await load(true);
        }
      })();
      reloading.finally(() => { reloading = null; });
    }
    return reloading;
  }

  function loadMore() {
    if (fetchingMore) return fetchingMore;
    if (items.length >= total) return Promise.resolve();
    const mine = generation;
    const work = (async () => {
      await pending; // after a reload on its way, so both see the same list
      if (mine !== generation) return;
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
      note(more);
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

  async function send(command, id) {
    const key = command + id;
    if (sending.has(key)) return;
    sending.add(key);
    try {
      await invoke(command, { id });
    } catch (e) {
      fail(e);
    }
    await reload();
    sending.delete(key);
  }

  function transfer(id) {
    const item = items.find((x) => x.id === id);
    if (item && gone(item)) toast(gone(item));
    else if (!item || !under(item)) send("clip_transfer", id);
  }

  const cancelTransfer = (id) => send("clip_cancel_transfer", id);

  // Whether any of these is still on the phone. A ticked item can be out of sight
  // (searched away, other tab) and have arrived since, so then ask before saying no.
  async function stillAway(ids) {
    const found = ids.filter((id) => away.has(id));
    if (!found.length || found.some((id) => rows.has(id))) return found.length > 0;
    try {
      const page = await invoke("clip_list", { tab: "history", query: "", offset: 0, limit: 5000 });
      for (const id of found) away.delete(id); // gone from the history is not "away"
      note(page.items);
    } catch (e) {
      return true;
    }
    return found.some((id) => away.has(id));
  }

  // One item: from a click or Enter on its row. Several: the ticked ones.
  async function paste(ids, plain, ticked) {
    if (!ids.length || pasting) return;
    if (!ticked) {
      const item = items.find((x) => x.id === ids[0]);
      if (item && item.away) {
        transfer(item.id);
        return;
      }
    }
    pasting = true;
    if (ticked && await stillAway(ids)) {
      pasting = false;
      const where = sync && sync.several ? "your phone or tablet" : "the phone";
      toast("Some items are still on " + where + ". Press Transfer first.", true);
      return;
    }
    hideSecrets();
    try {
      await invoke("clip_paste", { ids, plain });
    } catch (e) {
      fail(e);
    }
    pasting = false;
  }

  async function turnSyncOn() {
    try {
      await invoke("set_clipboard_option", { name: "sync", value: true });
    } catch (e) {
      fail(e);
      return;
    }
    q.focus();
    await reload();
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
    enterSeen = false;
    lone = false;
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
    if (e.key === "Enter") {
      // For the log only, and not waited for: counts and keys held, nothing copied.
      const seen = { items: items.length, busy: pasting, repeat: e.repeat, alt: e.altKey, win: e.metaKey };
      invoke("popup_enter", seen).catch(() => {});
    }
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
      if (e.repeat) {
        // With no Enter before it in this showing, it is either a key held since
        // before, which goes on repeating, or a new press the web view takes for
        // held because it missed the last release. That one pastes when let go.
        lone = !enterSeen;
        enterSeen = true;
        return;
      }
      enterSeen = true;
      await pasteChosen(e.shiftKey);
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

  async function pasteChosen(plain) {
    await pending;
    const id = focusId !== null ? focusId : items.length ? items[0].id : null;
    if (ticks.length) paste(ticks.slice(), plain, true);
    else if (id !== null) paste([id], plain);
  }

  // With the phone controls showing, keys belong to them.
  document.addEventListener("keydown", (e) => {
    if (!document.body.classList.contains("tray-mode")) onKey(e);
  });
  document.addEventListener("keyup", (e) => {
    if (e.key !== "Enter" || !lone) return;
    lone = false;
    pasteChosen(e.shiftKey);
  });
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
  for (const b of tabButtons) b.addEventListener("click", () => switchTab(b.dataset.tab));
  $("sync-on").addEventListener("click", turnSyncOn);
  $("plain").addEventListener("click", () => paste(ticks.slice(), true, true));
  $("paste").addEventListener("click", () => paste(ticks.slice(), false, true));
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
  // Measured with other letters, the name on the chip was cut for them.
  document.fonts.addEventListener("loadingdone", () => {
    chipSays = "";
    renderSync();
  });

  (async () => {
    await listen("popup-open", open);
    // Shown again: the page was reset when it was hidden; take in what was copied since.
    await listen("popup-show", async () => {
      q.focus();
      await load(true);
      ready();
    });
    await listen("history-changed", () => {
      if (!document.hidden) reload();
    });
    await open();
  })().catch(fail);
})();
