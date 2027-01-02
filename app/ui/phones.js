"use strict";
// The Phones page. All state lives in the Rust part; this only shows it and sends
// the person's choices back. Names are set with textContent, never as HTML.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  const SVG = "http://www.w3.org/2000/svg";

  let view = null;
  let explaining = false; // showing what the firewall rule is, before adding it
  let onPage = false;
  let asked = null; // the id of the question on screen
  let waited = false; // its Allow did not work at first
  let sent = 0; // numbers the requests, so a late answer cannot undo a newer one
  let taken = 0;
  let seconds = 0;
  let ticker = null;
  let listShown = "";
  const ringing = new Set(); // the ids of phones being called right now

  async function call(command, args, button) {
    const mine = ++sent;
    $("ph-error").hidden = true;
    if (button) button.disabled = true;
    try {
      const next = await invoke(command, args);
      if (mine > taken) {
        taken = mine;
        apply(next);
      }
      return true;
    } catch (e) {
      $("ph-error").textContent = String(e);
      $("ph-error").hidden = false;
      return false;
    } finally {
      if (button) button.disabled = false;
    }
  }

  const refresh = (opened) => call("phones_state", { opened });

  function icon(paths) {
    const svg = document.createElementNS(SVG, "svg");
    for (const [name, value] of Object.entries({ viewBox: "0 0 24 24", width: "20", height: "20" })) {
      svg.setAttribute(name, value);
    }
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", paths);
    svg.append(path);
    return svg;
  }

  const PHONE = "M9.5 3h5A2.5 2.5 0 0 1 17 5.5v13a2.5 2.5 0 0 1-2.5 2.5h-5A2.5 2.5 0 0 1 7 18.5v-13A2.5 2.5 0 0 1 9.5 3zM11 17.5h2";
  const TRASH = "M5 7h14M10 7V5h4v2M7 7l1 13h8l1-13";
  const PEN = "M4 20h4L19 9l-4-4L4 16zM13 7l4 4";
  const RING = "M9 5h6a1.5 1.5 0 0 1 1.5 1.5v11A1.5 1.5 0 0 1 15 19H9a1.5 1.5 0 0 1-1.5-1.5v-11A1.5 1.5 0 0 1 9 5zM4 9v6M20 9v6";
  const UNREACHABLE = "A device can be rung only while its clipboard sync or PC camera is on, or Tether is open on it.";

  // What became of a call.
  function say(text) {
    $("ph-ring").textContent = text;
    $("ph-ring").hidden = !text;
  }

  async function ring(phone, button) {
    ringing.add(phone.id);
    button.disabled = true;
    $("ph-error").hidden = true;
    say("Calling " + phone.name + "\u2026");
    try {
      const pickedUp = await invoke("phones_ring", { id: phone.id });
      say(pickedUp ? phone.name + " is ringing." : phone.name + " did not answer. " + UNREACHABLE);
    } catch (e) {
      say("");
      $("ph-error").textContent = String(e);
      $("ph-error").hidden = false;
    } finally {
      ringing.delete(phone.id);
      listShown = "";
      renderList();
    }
  }

  const day = (secs, month = "short") =>
    new Date(secs * 1000).toLocaleDateString("en-GB", { day: "numeric", month, year: "numeric" });
  const several = () => view.phones.length > 1;

  function button(kind, paths, word, phone, press) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "bt " + kind;
    b.setAttribute("aria-label", word + " " + phone.name);
    b.append(icon(paths), word);
    b.addEventListener("click", () => press(b));
    return b;
  }

  function row(phone) {
    const item = document.createElement("li");
    item.className = "fr ph-row";
    const tile = document.createElement("span");
    tile.className = "ph-icon";
    tile.append(icon(PHONE));
    const who = document.createElement("div");
    who.className = "ph-who";
    const name = document.createElement("span");
    name.className = "ph-name";
    name.textContent = phone.name;
    const about = document.createElement("small");
    if (several()) {
      const now = document.createElement("small");
      now.textContent = !phone.connected ? "Not connected"
        : phone.battery == null ? "Connected" : "Connected, battery " + phone.battery + "%";
      about.textContent = "Paired " + day(phone.paired_at, "long");
      who.append(name, now, about);
      // Not allowed here but on that device.
      if (phone.added_with) {
        const by = document.createElement("small");
        by.className = "ph-by";
        by.textContent = "Added with " + phone.added_with;
        who.append(by);
      }
    } else {
      about.textContent = "Paired " + day(phone.paired_at) + (phone.connected ? " \u00b7 Connected" : "");
      who.append(name, about);
    }
    const right = document.createElement("div");
    right.className = "r";
    const ringer = button("ph-ring", RING, "Ring", phone, (b) => ring(phone, b));
    ringer.disabled = !phone.connected || ringing.has(phone.id);
    if (!phone.connected) ringer.title = "Not connected. " + UNREACHABLE;
    right.append(ringer);
    // The only one needs no name of its own here, but it can get its own one back.
    if (several() || phone.own) right.append(button("ph-rename", PEN, "Rename", phone, () => askName(phone)));
    right.append(button("del ph-remove", TRASH, "Remove", phone, (b) =>
      several() ? askGone(phone) : call("phones_remove", { id: phone.id, withAdded: false }, b)));
    item.dataset.id = phone.id;
    item.append(tile, who, right);
    return item;
  }

  // Which device the open window is about.
  let about = null;

  function askGone(phone) {
    about = phone.id;
    $("ph-gone-title").textContent = "Remove " + phone.name + "?";
    // Ticked each time: a stolen phone could have left another one behind.
    $("ph-gone-too").checked = true;
    nameAdded();
    $("ph-gone").showModal();
  }

  const listed = (names) =>
    names.length < 2 ? names.join("") : names.slice(0, -1).join(", ") + " and " + names[names.length - 1];

  // What the device of the question let in, also what came while it is open.
  function nameAdded() {
    const phone = view.phones.find((p) => p.id === about);
    const added = (phone && phone.added) || [];
    $("ph-gone-added").hidden = !added.length;
    if (!added.length) return;
    $("ph-gone-names").textContent = "Also remove " + listed(added);
    $("ph-gone-why").textContent = (added.length === 1 ? "It was" : "They were") + " added with " + phone.name + ".";
  }

  function askName(phone) {
    about = phone.id;
    $("ph-name").value = phone.name;
    $("ph-name-own").textContent = "It calls itself " + (phone.own || phone.name) + ". Leave this empty to use that name.";
    $("ph-name-no").hidden = true;
    $("ph-naming").showModal();
    $("ph-name").select();
  }

  function closeWindows() {
    $("ph-gone").close();
    $("ph-naming").close();
  }

  // The list may have been drawn again meanwhile, and the button that opened it with it.
  function focusRow(id, kind) {
    const row = [...$("ph-list").children].find((r) => r.dataset.id === id);
    const b = row && row.querySelector("." + kind);
    if (b) b.focus();
  }

  $("ph-gone").addEventListener("close", () => {
    if ($("ph-ask").hidden) focusRow(about, "ph-remove");
  });
  $("ph-naming").addEventListener("close", () => {
    if ($("ph-ask").hidden) focusRow(about, "ph-rename");
  });
  $("ph-gone-no").addEventListener("click", () => $("ph-gone").close());
  $("ph-gone-yes").addEventListener("click", () => {
    $("ph-gone").close();
    call("phones_remove", { id: about, withAdded: !$("ph-gone-added").hidden && $("ph-gone-too").checked });
  });
  $("ph-name-cancel").addEventListener("click", () => $("ph-naming").close());
  $("ph-naming-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const save = $("ph-name-save");
    if (save.disabled) return;
    save.disabled = true;
    const mine = ++sent;
    try {
      const next = await invoke("phones_rename", { id: about, name: $("ph-name").value });
      if (mine > taken) {
        taken = mine;
        apply(next);
      }
      $("ph-naming").close();
    } catch (no) {
      // Here and not on the page, which lies behind.
      $("ph-name-no").textContent = String(no);
      $("ph-name-no").hidden = false;
      $("ph-name").focus();
    } finally {
      save.disabled = false;
    }
  });

  function renderList() {
    const wanted = JSON.stringify(view.phones);
    if (wanted === listShown) return;
    listShown = wanted;
    const at = document.activeElement;
    const kind = at && ["ph-ring", "ph-rename", "ph-remove"].find((k) => at.classList.contains(k));
    const id = kind && at.closest("li").dataset.id;
    $("ph-title").textContent = several() ? "Phones and tablets" : "Phones";
    $("ph-list").classList.toggle("three", several() || view.phones.some((p) => p.own));
    $("ph-list").replaceChildren(...view.phones.map(row));
    if (kind) focusRow(id, kind);
    // The one it is about was removed elsewhere.
    if (!view.phones.some((p) => p.id === about)) closeWindows();
    else nameAdded();
    $("ph-list").hidden = !view.phones.length;
    $("ph-none").hidden = view.phones.length > 0;
    $("ph-away").hidden = view.phones.every((p) => p.connected);
  }

  function countdown() {
    $("ph-left").textContent = seconds === 1 ? "1 second left." : seconds + " seconds left.";
  }

  function stopTicker() {
    clearInterval(ticker);
    ticker = null;
  }

  function renderCard() {
    const code = view.code;
    // Without the rule, the explanation and its Allow button are always there.
    const asking = (explaining || view.rule_missing) && !code;
    $("ph-tile").classList.toggle("code", !!code);
    $("ph-idle").toggleAttribute("hidden", !!code);
    $("ph-qr").hidden = !code;
    if (code) $("ph-qr").src = code.picture;
    else $("ph-qr").removeAttribute("src");
    $("ph-explain").hidden = !asking;
    $("ph-left").hidden = !code;
    $("ph-show").hidden = !!code || asking;
    $("ph-show").disabled = !!view.full;
    $("ph-full").hidden = !view.full;
    $("ph-allow").hidden = !asking;
    $("ph-new").hidden = !code;
    $("ph-cancel").hidden = !code && !explaining;
    stopTicker();
    if (code) {
      seconds = code.seconds;
      countdown();
      ticker = setInterval(() => {
        seconds -= 1;
        if (seconds > 0) return countdown();
        stopTicker();
        return refresh(false);
      }, 1000);
    }
  }

  function renderLights() {
    const lights = view.lights;
    $("ph-lights").hidden = !lights;
    if (!lights) return;
    for (const [id, value] of [["ph-effect", lights.effect], ["ph-color", lights.color]]) {
      if (document.activeElement !== $(id) && !$(id).dataset.typing) $(id).value = value;
    }
  }

  $("ph-screen").addEventListener("click", async () => {
    await call("phones_set_screen", { on: $("ph-screen").getAttribute("aria-checked") !== "true" });
  });

  // What Rust says of the switch for administrator windows, where words help.
  const ADMIN = {
    starting: "Waiting for Windows\u2026",
    restarted: "Off since the restart. Turn it on again here.",
    refused: "Windows did not get permission, so this stays off.",
    failed: "The helper for this could not start, so this stays off.",
    ended: "This stopped by itself. Turn it on again here.",
    admin: "Tether itself runs as administrator, and then a phone has no mouse and keyboard. " +
      "Quit Tether and start it normally.",
  };
  const ADMIN_WAIT = "This PC was just used from a phone, so this cannot be turned on yet. " +
    "It can in half a minute at most. Press it here on the PC: a phone cannot.";
  let adminTimer = null;

  function renderAdmin() {
    const admin = view.admin;
    clearTimeout(adminTimer);
    $("ph-admin-row").hidden = !admin;
    if (!admin) return;
    // Turning it off works always, also while Windows still asks.
    const on = admin.says === "on" || admin.says === "starting";
    const waits = !on && admin.says !== "admin" && admin.wait > 0;
    $("ph-admin").setAttribute("aria-checked", String(on));
    $("ph-admin").setAttribute("aria-disabled", String(waits || admin.says === "admin"));
    const note = waits ? ADMIN_WAIT : ADMIN[admin.says] || "";
    // Not said again when it is the same.
    if ($("ph-admin-note").textContent !== note) $("ph-admin-note").textContent = note;
    // Looks once more, when it can be turned on.
    if (waits) adminTimer = setTimeout(() => { if (onPage) refresh(false); }, admin.wait * 1000);
  }

  $("ph-admin").addEventListener("click", () => {
    if ($("ph-admin").getAttribute("aria-disabled") === "true") return;
    call("phones_set_admin", { on: $("ph-admin").getAttribute("aria-checked") !== "true" });
  });

  // The same for the processor's temperature.
  const HEAT = {
    starting: "Waiting for Windows\u2026",
    empty: "This is on, but the driver gives no temperature now. Another program may be using it.",
    restarted: ADMIN.restarted,
    refused: ADMIN.refused,
    failed: "The part that reads it could not start, so this stays off.",
    ended: ADMIN.ended,
    processor: "Not on this processor: Tether can read it only from AMD Ryzen and its relatives.",
    missing: "This needs a driver first.",
    stopped: "This needs a driver that runs.",
  };
  // And for the button that gets its driver.
  const INSTALL = {
    downloading: "Downloading\u2026",
    installing: "Installing. Windows may ask you to allow it.",
    refused: "Windows did not get permission, so nothing was installed.",
    offline: "The driver could not be downloaded. Check the internet connection, then try again.",
    wrong: "What was downloaded is not the file that Tether knows, so it was not opened.",
    blocked: "A half-removed copy of PawnIO is in the way. Tether can clean it up and then install the driver.",
    restart: "Restart this PC. Then the driver is ready, or can be installed.",
    failed: "The driver could not be installed. Restart this PC, then try again.",
  };
  const DRIVER_WAIT = "This PC was just used from a phone, so the driver cannot be installed yet. " +
    "It can in half a minute at most. Press it here on the PC: a phone cannot.";
  let heatTimer = null;

  // Not said again when it is the same.
  function note(id, text) {
    if ($(id).textContent !== text) $(id).textContent = text;
  }

  function renderHeat() {
    const heat = view.heat;
    clearTimeout(heatTimer);
    $("ph-heat-part").hidden = !heat;
    if (!heat) return;
    const driver = heat.says === "missing" || heat.says === "stopped";
    const never = driver || heat.says === "processor";
    // Turning it off works always.
    const waits = !heat.on && !never && heat.wait > 0;
    $("ph-heat").setAttribute("aria-checked", String(heat.on));
    $("ph-heat").setAttribute("aria-disabled", String(!heat.on && (never || waits)));
    const now = heat.says === "off" && heat.install === "done" ? "The driver is installed. Now turn this on." : "";
    note("ph-heat-note", waits ? ADMIN_WAIT : HEAT[heat.says] || now);

    const get = $("ph-driver-get");
    const busy = heat.install === "downloading" || heat.install === "installing";
    const later = driver && !busy && heat.wait > 0;
    // The button goes, and the switch is what comes next.
    if (!driver && document.activeElement === get) $("ph-heat").focus();
    $("ph-driver-row").hidden = !driver;
    $("ph-driver-title").textContent = heat.says === "stopped" ? "The driver does not run" : "A driver is missing";
    get.textContent = heat.install === "blocked" ? "Clean up and install" : "Install the driver";
    get.setAttribute("aria-disabled", String(busy || later));
    const off = heat.says === "stopped" ? "It is installed. Restart this PC first; if that does not help, install it again." : "";
    note("ph-driver-note", later ? DRIVER_WAIT : INSTALL[heat.install] || off);
    if (waits || later) heatTimer = setTimeout(() => { if (onPage) refresh(false); }, heat.wait * 1000);
  }

  $("ph-heat").addEventListener("click", () => {
    if ($("ph-heat").getAttribute("aria-disabled") === "true") return;
    call("phones_set_heat", { on: $("ph-heat").getAttribute("aria-checked") !== "true" });
  });

  $("ph-driver-get").addEventListener("click", () => {
    if ($("ph-driver-get").getAttribute("aria-disabled") === "true") return;
    call(view.heat.install === "blocked" ? "phones_clean_driver" : "phones_install_driver", {});
  });

  $("ph-shape").addEventListener("click", async () => {
    await call("phones_set_shape", { on: $("ph-shape").getAttribute("aria-checked") !== "true" });
  });
  // What Windows did not put back after a phone had changed the screen's size. The page hears by
  // itself when that has changed.
  $("ph-note-back").addEventListener("click", () => invoke("screen_shape_back"));
  $("ph-note-open").addEventListener("click", () => invoke("screen_settings").catch((e) => say(String(e))));
  $("ph-note-close").addEventListener("click", () => invoke("screen_leave"));
  $("ph-forget-shapes").addEventListener("click", () => call("phones_forget_shapes", {}, $("ph-forget-shapes")));

  // How the driver behind the gamepad is, or that Tether itself is in the way: title, text, and
  // whether the driver's page helps.
  const NEEDS = "Games see your phone as a controller only with ViGEmBus. Install it, then try again.";
  const DRIVERS = {
    missing: ["A driver is missing", NEEDS, true],
    old: ["The driver is too old", NEEDS, true],
    off: ["The driver is off", "Restart this PC, then try again.", false],
    ready: ["Ready", "Open Gamepad on your phone to play.", false],
    admin: ["Tether runs as administrator", "Quit Tether and start it normally, then open Gamepad on your phone.", false],
  };
  let padAsked = 0;

  // Asked when the page opens, when the person comes back to it (perhaps from installing the
  // driver) and when a phone was refused, not with every refresh.
  async function askPad() {
    const mine = ++padAsked;
    const driver = DRIVERS[await invoke("phones_gamepad").catch(() => null)];
    if (mine !== padAsked) return;
    $("ph-pad").hidden = !driver;
    if (!driver) return;
    $("ph-pad-title").textContent = driver[0];
    $("ph-pad-about").textContent = driver[1];
    $("ph-pad-get").hidden = !driver[2];
  }

  $("ph-pad-get").addEventListener("click", async () => {
    $("ph-error").hidden = true;
    try {
      await invoke("phones_gamepad_page");
    } catch (e) {
      $("ph-error").textContent = String(e);
      $("ph-error").hidden = false;
    }
  });

  // The download manager: dot, title, text, and what the button does. Asked for on its own, as
  // the answer needs a look at Windows.
  const GOPEED = {
    running: ["ok", "Gopeed Custom found", "It is running."],
    stopped: ["ok", "Gopeed Custom found", "It is not running."],
    closed: ["warn", "Gopeed Custom found", "It is running, but Tether cannot reach it. Quit Gopeed Custom and start it again. " +
      "If that does not help, it needs an update.", "Look again"],
    another: ["warn", "Another Gopeed Custom", "This is not the one you turned this on for, so your phones cannot use it. " +
      "Choose it only if you moved or replaced Gopeed Custom yourself.", "Use this one"],
    missing: ["warn", "Gopeed Custom not found", "Install Gopeed Custom on this PC, then look again. " +
      "The ordinary Gopeed does not work with Tether.", "Look again"],
  };
  let down = null;
  let downAsked = 0;

  function renderDownloads() {
    $("ph-down").hidden = !down;
    if (!down) return;
    const [dot, title, text, button] = GOPEED[down.says];
    // Turning it off works always.
    $("ph-down-on").setAttribute("aria-checked", String(down.on));
    $("ph-down-on").setAttribute("aria-disabled", String(!down.on && !down.path));
    $("ph-down-dot").className = "dot " + dot;
    note("ph-down-title", title);
    note("ph-down-text", text + (down.on && down.says === "stopped" ? " A phone can start it." : ""));
    // Turning it on is a yes to this very program, so it is to be seen before that.
    note("ph-down-path", down.path || "");
    $("ph-down-path").hidden = !down.path || (down.on && down.says !== "another");
    $("ph-down-state").title = down.path || "";
    // The button goes, and the switch is what comes next.
    if (!button && document.activeElement === $("ph-down-do")) $("ph-down-on").focus();
    $("ph-down-do").hidden = !button;
    $("ph-down-do").textContent = button || "";
  }

  async function askDownloads(command = "phones_downloads", args = {}) {
    const mine = ++downAsked;
    $("ph-down-do").setAttribute("aria-disabled", "true");
    if (command !== "phones_downloads") $("ph-error").hidden = true;
    try {
      const next = await invoke(command, args);
      if (mine !== downAsked) return;
      down = next;
    } catch (e) {
      if (command === "phones_downloads") return;
      $("ph-error").textContent = String(e);
      $("ph-error").hidden = false;
      // It was used all the same.
      if (mine === downAsked) await askDownloads();
      return;
    } finally {
      if (mine === downAsked) $("ph-down-do").removeAttribute("aria-disabled");
    }
    renderDownloads();
  }

  $("ph-down-on").addEventListener("click", () => {
    if ($("ph-down-on").getAttribute("aria-disabled") === "true") return;
    askDownloads("phones_set_downloads", { path: down.on ? null : down.path });
  });
  $("ph-down-do").addEventListener("click", () => {
    if ($("ph-down-do").getAttribute("aria-disabled") === "true") return;
    if (down.says === "another") askDownloads("phones_set_downloads", { path: down.path });
    else askDownloads();
  });

  let soundList = "";

  function renderTv() {
    const tv = view.tv;
    $("ph-tv").hidden = !tv;
    if (!tv) return;
    $("ph-tv-screen").value = tv.screen;
    $("ph-tv-lights").value = tv.lights;
    $("ph-tv-lights-row").hidden = !view.lights;
    $("ph-tv-color-row").hidden = !view.lights || tv.lights !== "color";
    for (const [id, value] of [["ph-tv-effect", tv.color.effect], ["ph-tv-color", tv.color.color]]) {
      if (document.activeElement !== $(id) && !$(id).dataset.typing) $(id).value = value;
    }
    const list = [{ id: "", name: "Let Windows decide" }, ...tv.outputs];
    // The chosen one keeps its place while the TV is off.
    if (tv.sound && !tv.outputs.some((o) => o.id === tv.sound.id)) {
      list.push({ id: tv.sound.id, name: tv.sound.name + " (not there now)" });
    }
    // Rebuilt only when it changes: that would close an open list.
    const key = JSON.stringify(list);
    if (key !== soundList) {
      soundList = key;
      $("ph-tv-sound").replaceChildren(...list.map((o) => new Option(o.name, o.id)));
    }
    $("ph-tv-sound").value = tv.sound ? tv.sound.id : "";
    $("ph-tv-missing").hidden = !tv.missing;
  }

  // Rust decides both; the page only says so.
  const WAIT = "This PC was just used from a phone, so Allow does not work yet. " +
    "It will in half a minute at most. Press it here on the PC: a phone cannot.";
  const HERE = "Press Allow here on the PC: a phone cannot.";

  function renderQuestion() {
    const q = onPage ? view.question : null;
    $("ph-ask").hidden = !q;
    if (!q) {
      asked = null;
      return;
    }
    closeWindows();
    $("ph-ask-text").textContent = (view.phones.length ? "A phone or tablet" : "A phone") +
      " showed the code. Allow it only if it is yours.";
    $("ph-ask-same").hidden = !q.becomes;
    $("ph-ask-same").textContent = !q.becomes ? ""
      : "You already have a device called " + q.name + ". This one becomes " + q.becomes + ".";
    const again = q.id === asked;
    waited = q.wait || (again && waited);
    $("ph-yes").disabled = q.wait;
    $("ph-ask-wait").hidden = !waited;
    $("ph-ask-wait").textContent = !waited ? "" : q.wait ? WAIT : HERE;
    if (again) return;
    asked = q.id;
    $("ph-ask-title").textContent = "Allow " + q.name + "?";
    // Enter pressed out of habit must not let a phone in.
    $("ph-deny").focus();
  }

  const reply = (allow, button) => call("phones_answer", { id: asked, allow }, button);

  // The code only works while it can be seen.
  function leave() {
    onPage = false;
    explaining = false;
    stopTicker();
    say("");
    $("ph-ask").hidden = true;
    asked = null;
    closeWindows();
    call("phones_leave", {});
  }

  function apply(next) {
    view = next;
    if (view.need_rule) explaining = true;
    if (view.code) explaining = false;
    $("ph-key").hidden = !view.key_lost;
    $("ph-public").hidden = !view.public_network;
    $("ph-norule").hidden = !view.rule_missing;
    $("ph-tail").hidden = !view.away_missing;
    $("ph-rule").hidden = !view.rule_left;
    renderList();
    renderCard();
    renderLights();
    renderTv();
    $("ph-screen").setAttribute("aria-checked", String(!!view.screen));
    renderAdmin();
    renderHeat();
    $("ph-shape-row").hidden = view.shape === null;
    $("ph-shape").setAttribute("aria-checked", String(!!view.shape));
    $("ph-shapes-row").hidden = !view.shape_sizes;
    $("ph-note-row").hidden = !view.note;
    $("ph-note").textContent = view.note || "";
    $("ph-note-back").hidden = !view.note_back;
    if (view.need_rule) $("ph-allow").focus();
    renderQuestion();
  }

  $("ph-show").addEventListener("click", () => call("phones_pair", {}, $("ph-show")));
  $("ph-new").addEventListener("click", () => call("phones_pair", {}, $("ph-new")));
  $("ph-allow").addEventListener("click", () => call("phones_allow", {}, $("ph-allow")));
  $("ph-tail-allow").addEventListener("click", () => call("phones_allow_away", {}, $("ph-tail-allow")));
  $("ph-cancel").addEventListener("click", () => {
    explaining = false;
    call("phones_cancel", {}, $("ph-cancel"));
  });
  $("ph-yes").addEventListener("click", () => reply(true, $("ph-yes")));
  $("ph-deny").addEventListener("click", () => reply(false, $("ph-deny")));
  document.addEventListener("keydown", (e) => {
    if ($("ph-ask").hidden) return;
    if (e.key === "Escape") {
      e.preventDefault();
      reply(false, $("ph-deny"));
    } else if (e.key === "Tab") {
      // Keep the focus inside the box.
      e.preventDefault();
      $(document.activeElement === $("ph-deny") && !$("ph-yes").disabled ? "ph-yes" : "ph-deny").focus();
    }
  });
  $("ph-remove-rule").addEventListener("click", () => call("phones_remove_rule", {}, $("ph-remove-rule")));

  async function saveLights() {
    const saved = await call("phones_set_lights", { effect: $("ph-effect").value, color: $("ph-color").value });
    if (saved) {
      delete $("ph-effect").dataset.typing;
      delete $("ph-color").dataset.typing;
      renderLights();
    }
  }
  for (const id of ["ph-effect", "ph-color"]) {
    $(id).addEventListener("input", () => { $(id).dataset.typing = "1"; });
    $(id).addEventListener("change", saveLights);
    $(id).addEventListener("keydown", (e) => {
      if (e.key === "Enter") $(id).blur();
    });
  }

  async function saveTv() {
    const saved = await call("phones_set_tv", {
      screen: $("ph-tv-screen").value,
      lights: $("ph-tv-lights").value,
      sound: $("ph-tv-sound").value || null,
    });
    // A refused choice goes back to what is saved.
    if (!saved) renderTv();
  }
  for (const id of ["ph-tv-screen", "ph-tv-lights", "ph-tv-sound"]) $(id).addEventListener("change", saveTv);

  async function saveTvColor() {
    const saved = await call("phones_set_tv_color", { effect: $("ph-tv-effect").value, color: $("ph-tv-color").value });
    if (saved) {
      delete $("ph-tv-effect").dataset.typing;
      delete $("ph-tv-color").dataset.typing;
      renderTv();
    }
  }
  for (const id of ["ph-tv-effect", "ph-tv-color"]) {
    $(id).addEventListener("input", () => { $(id).dataset.typing = "1"; });
    $(id).addEventListener("change", saveTvColor);
    $(id).addEventListener("keydown", (e) => {
      if (e.key === "Enter") $(id).blur();
    });
  }

  document.querySelectorAll(".side button").forEach((b) => {
    b.addEventListener("click", () => {
      if (b.id === "nav-phones") {
        onPage = true;
        refresh(true);
        askPad();
        askDownloads();
      } else if (onPage) {
        leave();
      }
    });
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && onPage && view && (view.code || view.question)) call("phones_cancel", {});
    if (!document.hidden && onPage) {
      askPad();
      askDownloads();
    }
  });
  listen("phones", () => {
    if (onPage) refresh(false);
  });

  listen("gamepad", () => {
    if (onPage) askPad();
  });
  window.addEventListener("focus", () => {
    if (!onPage) return;
    askPad();
    askDownloads();
  });

  // "Find my phone" in the tray rang nothing: show this page and say why.
  async function showNotice() {
    const text = await invoke("ring_notice");
    if (!text) return;
    $("nav-phones").click();
    say(text);
  }
  listen("ring-notice", showNotice);
  showNotice();
})();
