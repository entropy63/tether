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
  const RING = "M9 5h6a1.5 1.5 0 0 1 1.5 1.5v11A1.5 1.5 0 0 1 15 19H9a1.5 1.5 0 0 1-1.5-1.5v-11A1.5 1.5 0 0 1 9 5zM4 9v6M20 9v6";
  const UNREACHABLE = "A phone can be rung only while its clipboard sync is on or Tether is open on it.";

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

  const day = (secs) =>
    new Date(secs * 1000).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });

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
    about.textContent = "Paired " + day(phone.paired_at) + (phone.connected ? " \u00b7 Connected" : "");
    who.append(name, about);
    const right = document.createElement("div");
    right.className = "r";
    const ringer = document.createElement("button");
    ringer.type = "button";
    ringer.className = "bt ph-ring";
    ringer.setAttribute("aria-label", "Ring " + phone.name);
    ringer.append(icon(RING), "Ring");
    ringer.disabled = !phone.connected || ringing.has(phone.id);
    if (!phone.connected) ringer.title = "Not connected. " + UNREACHABLE;
    ringer.addEventListener("click", () => ring(phone, ringer));
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "bt ph-remove";
    remove.setAttribute("aria-label", "Remove " + phone.name);
    remove.append(icon(TRASH), "Remove");
    remove.addEventListener("click", () => call("phones_remove", { id: phone.id }, remove));
    right.append(ringer, remove);
    item.append(tile, who, right);
    return item;
  }

  function renderList() {
    const wanted = JSON.stringify(view.phones);
    if (wanted === listShown) return;
    listShown = wanted;
    $("ph-list").replaceChildren(...view.phones.map(row));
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
      } else if (onPage) {
        leave();
      }
    });
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && onPage && view && (view.code || view.question)) call("phones_cancel", {});
    if (!document.hidden && onPage) askPad();
  });
  listen("phones", () => {
    if (onPage) refresh(false);
  });

  listen("gamepad", () => {
    if (onPage) askPad();
  });
  window.addEventListener("focus", () => {
    if (onPage) askPad();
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
