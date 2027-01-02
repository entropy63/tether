"use strict";
// The settings window. All state lives in the Rust part; this only shows it and
// sends the person's choices back. Device names are set with textContent, never HTML.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const appWindow = window.__TAURI__.window.getCurrentWindow();
  const $ = (id) => document.getElementById(id);

  let state = null;
  let phones = null; // null = still looking
  let phonesError = "";
  let recording = false;
  let asking = null; // the open confirm box: { now, later }

  function showError(err) {
    $("error").textContent = String(err);
    $("error").hidden = false;
  }

  // Returns false when the command failed (and shows why).
  async function call(cmd, args) {
    $("error").hidden = true;
    try {
      const next = await invoke(cmd, args);
      if (next && next.settings) apply(next);
      return true;
    } catch (e) {
      showError(e);
      return false;
    }
  }

  /* ---------- Phone sound ---------- */

  // Only what the phone reported, or what was just asked of it; `null` hides the row.
  let sound = null;
  let sliding = false;
  const WAVES = "M16.5 9a4 4 0 0 1 0 6M19 6.5a7.5 7.5 0 0 1 0 11";
  const CROSS = "M17 9.5l5 5M22 9.5l-5 5";

  async function loadSound() {
    try {
      sound = await invoke("phone_sound");
    } catch {
      sound = null;
    }
    renderSound();
  }

  function renderSound() {
    $("sound").hidden = !sound;
    if (!sound) return;
    const on = sound.connected;
    $("snd-dot").className = on ? "dot ok" : "dot";
    const doing = sound.playing === null ? "Connected" : sound.playing ? "Playing" : "Paused";
    $("snd-text").textContent = on ? doing : "Not connected";
    $("snd-name").textContent = sound.name;
    $("snd-play-icon").setAttribute("d", on && sound.playing ? "M8 5v14M16 5v14" : "M8 5l11 7-11 7z");
    $("snd-mute-icon").setAttribute("d", sound.muted ? CROSS : WAVES);
    $("snd-mute").setAttribute("aria-pressed", String(sound.muted === true));
    $("snd-mute").setAttribute("aria-label", sound.muted ? "Unmute" : "Mute");
    for (const id of ["snd-prev", "snd-play", "snd-next", "snd-mute", "snd-vol"]) $(id).disabled = !on;
    if (!sliding) {
      $("snd-vol").value = String(sound.volume ?? 0);
      $("snd-pct").textContent = sound.volume === null ? "" : sound.volume + "%";
    }
  }

  async function soundDo(action) {
    try {
      // Not there after all: look again, so the row says so.
      if (!(await invoke("phone_sound_do", { id: sound.id, action }))) await loadSound();
    } catch (e) {
      showError(e);
    }
  }

  $("snd-prev").addEventListener("click", () => soundDo({ do: "previous" }));
  $("snd-play").addEventListener("click", () => soundDo({ do: "play_pause" }));
  $("snd-next").addEventListener("click", () => soundDo({ do: "next" }));
  $("snd-mute").addEventListener("click", () => {
    const muted = !sound.muted;
    sound.muted = muted;
    renderSound();
    soundDo({ do: "set_muted", muted });
  });
  $("snd-vol").addEventListener("input", () => {
    sliding = true;
    $("snd-pct").textContent = $("snd-vol").value + "%";
  });
  $("snd-vol").addEventListener("change", () => {
    sliding = false;
    sound.volume = Number($("snd-vol").value);
    renderSound();
    soundDo({ do: "set_volume", percent: sound.volume });
  });

  /* ---------- Clipboard page ---------- */

  const DAYS = [1, 3, 7, 14, 30, 90, 180, 365, 0];
  const PROBLEMS = {
    locked: "The clipboard history cannot be opened, so nothing is being kept. Open the clipboard to start a new one.",
    damaged: "Some items could not be read. The damaged files were copied aside.",
    failed: "The clipboard history could not be opened.",
  };

  const dayName = (n) => (n === 0 ? "Never" : n === 1 ? "1 day" : n + " days");

  function setDays(select, value) {
    const list = DAYS.includes(value) ? DAYS : [...DAYS, value].sort((a, b) => (a || 1e9) - (b || 1e9));
    if (select.options.length !== list.length) {
      select.replaceChildren(...list.map((n) => new Option(dayName(n), String(n))));
    }
    select.value = String(value);
  }

  function renderLimit(mb) {
    const input = $("max");
    // The unit the person picked stays; at first, whole gigabytes are shown as GB.
    const shown = $("unit").dataset.shown;
    const gb = shown === "gb" || (shown !== "mb" && mb >= 1024 && mb % 1024 === 0);
    $("unit").value = mb === 0 ? "none" : gb ? "gb" : "mb";
    $("unit").dataset.shown = $("unit").value;
    input.hidden = mb === 0;
    input.value = mb === 0 ? "" : String(gb ? Math.round((mb / 1024) * 100) / 100 : mb);
    delete input.dataset.typing;
  }

  function size(bytes) {
    if (bytes < 1024 * 1024) return Math.ceil(bytes / 1024) + " KB";
    if (bytes < 1024 ** 3) return Math.round(bytes / 1024 / 1024) + " MB";
    return (bytes / 1024 ** 3).toFixed(1) + " GB";
  }

  function renderClipboard() {
    const set = state.settings.clipboard;
    const info = state.clipboard;
    $("sync").setAttribute("aria-checked", String(!!set.sync));
    $("phone-clip").setAttribute("aria-checked", String(!!set.phone_clipboard));
    $("phone-clip").disabled = !set.sync;
    $("mask").setAttribute("aria-checked", String(set.mask_private));
    document.querySelectorAll("select[data-days]").forEach((s) => setDays(s, set[s.dataset.days]));
    if (!$("max").dataset.typing) renderLimit(set.max_mb);
    $("clip-problem").textContent = info.problem ? PROBLEMS[info.problem] || PROBLEMS.failed : "";
    $("clip-problem").hidden = !info.problem || info.old_waits;
    $("usage").textContent = info.problem === "locked" ? ""
      : info.count.toLocaleString("en-US") + (info.count === 1 ? " item, " : " items, ") + size(info.bytes) + " now.";
    const kept = (until) => until ? "Kept until " + day(until) + ", in case something is missing." : "";
    $("old-clip").hidden = !info.old_until && !info.old_waits;
    $("old-clip-do").hidden = !!info.old_waits;
    $("old-clip-until").textContent = info.old_waits
      ? "Close and start Tether to finish. Quit is in the menu of its icon by the clock." : kept(info.old_until);
    $("after-clip").hidden = !info.after_until;
    $("after-clip-until").textContent = kept(info.after_until);
  }

  // As long as both are kept.
  const KEPT_DAYS = 14;
  const DAY = 24 * 60 * 60 * 1000;
  const day = (ms) => new Date(ms).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });

  function askOldBack() {
    ask("Put the old clipboard back?",
      "First turn off \u201cSync with phone\u201d here, or put it back on your other devices too: otherwise they bring "
        + "their later changes again. This PC\u2019s clipboard goes back to "
        + day(state.clipboard.old_until - KEPT_DAYS * DAY)
        + ". What you copied since then leaves the list, and files deleted since then do not come back. "
        + "Your clipboard of today is kept aside for 14 days, then deleted.",
      "Put back", () => call("clip_go_back"), null);
  }

  function askOldDelete() {
    ask("Delete the clipboard from before the update?",
      "It still holds what was deleted since, passwords too. After this there is no way back to it. "
        + "Your clipboard of today stays, and other devices keep theirs.",
      "Delete now", () => call("clip_delete_old", { after: false }), null);
  }

  function askAfterDelete() {
    ask("Delete the clipboard from after the update?",
      "It holds what you copied before you put the old one back, passwords too. After this there is no way to it. "
        + "Your clipboard of today stays, and other devices keep theirs.",
      "Delete now", () => call("clip_delete_old", { after: true }), null);
  }

  // What the number and unit boxes say, in megabytes; null when it is not a usable number.
  function typedLimit() {
    const n = Number($("max").value.trim().replace(",", "."));
    const mb = Math.round($("unit").value === "gb" ? n * 1024 : n);
    return Number.isFinite(mb) && mb >= 1 && mb <= 10485760 ? mb : null;
  }

  async function saveLimit(mb) {
    delete $("max").dataset.typing;
    if (mb !== null) await call("set_clipboard_option", { name: "max_mb", value: mb });
    renderLimit(state.settings.clipboard.max_mb);
  }

  /* ---------- Claude page: its switches ---------- */

  const CLAUDE = ["on", "power", "clipboard"];

  function renderClaude() {
    const set = state.settings.claude;
    for (const name of CLAUDE) {
      $("cl-" + name).setAttribute("aria-checked", String(set[name]));
      // The other two wait for the first and keep what was chosen.
      $("cl-" + name).disabled = name !== "on" && !set.on;
    }
  }

  /* ---------- Shortcuts page ---------- */

  function caps(names) {
    const out = [];
    names.forEach((name, i) => {
      if (i) out.push("+");
      const k = document.createElement("span");
      k.className = "key";
      k.textContent = name;
      out.push(k);
    });
    $("combo").replaceChildren(...out);
  }

  function renderShortcuts() {
    const set = state.settings.clipboard;
    const info = state.clipboard;
    const winvActive = set.use_win_v && !info.winv_waiting;
    if (winvActive && recording) recording = false;
    $("winv").setAttribute("aria-checked", String(set.use_win_v));
    $("winv-waiting").hidden = !info.winv_waiting;
    $("change").hidden = winvActive;
    $("change").textContent = recording ? "Cancel" : "Change";
    $("combo-error").textContent = info.shortcut_error || "";
    $("combo-error").hidden = !info.shortcut_error || recording;
    if (recording) return;
    caps(info.shortcut_label ? info.shortcut_label.split("+") : ["Not set"]);
    $("combo-help").textContent = winvActive ? "Turn off Use Win+V to choose another." : "";
    $("combo-help").hidden = !winvActive;
  }

  function held(e) {
    return { win: e.metaKey || metaDown, ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey };
  }

  function heldNames(m) {
    return [m.win && "Win", m.ctrl && "Ctrl", m.alt && "Alt", m.shift && "Shift"].filter(Boolean);
  }

  let metaDown = false;

  function record(on) {
    recording = on;
    metaDown = false;
    $("change").textContent = on ? "Cancel" : "Change";
    if (!on) {
      if (state) renderShortcuts();
      return;
    }
    $("error").hidden = true;
    $("combo-error").hidden = true;
    $("combo").textContent = "Press the new keys";
    $("combo-help").textContent = "Win, Ctrl or Alt with a letter, number or F key. Esc cancels.";
    $("combo-help").hidden = false;
  }

  function onRecordKey(e) {
    if (!recording) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Meta" || e.key === "OS") metaDown = true;
    const m = held(e);
    if (e.key === "Escape") return record(false);
    if (["Meta", "OS", "Control", "Alt", "AltGraph", "Shift"].includes(e.key)) {
      caps(heldNames(m));
      return undefined;
    }
    // On Windows keyCode is the virtual-key code, whatever the keyboard language.
    const k = e.keyCode;
    const name = (k >= 65 && k <= 90) || (k >= 48 && k <= 57) ? String.fromCharCode(k)
      : k >= 112 && k <= 135 ? "F" + (k - 111) : "";
    if (!name || !(m.win || m.ctrl || m.alt)) {
      $("combo").textContent = "Press the new keys";
      $("combo-help").textContent = name ? "Hold Win, Ctrl or Alt as well. Esc cancels."
        : "That key cannot be used. Pick a letter, number or F key. Esc cancels.";
      return undefined;
    }
    recording = false;
    metaDown = false;
    caps([...heldNames(m), name]);
    $("combo-help").hidden = true;
    $("change").textContent = "Change";
    call("set_shortcut", { shortcut: { ...m, key: k } }).then(renderShortcuts);
    return undefined;
  }

  /* ---------- Confirm box (no native dialogs) ---------- */

  // `yes` is what the button for `now` says.
  function ask(title, text, yes, now, later) {
    asking = { now, later, back: document.activeElement };
    $("confirm-title").textContent = title;
    $("confirm-text").textContent = text;
    $("confirm-now").textContent = yes;
    $("confirm-later").hidden = !later;
    $("confirm").hidden = false;
    $("confirm-cancel").focus();
  }

  function answer(choice) {
    if (!asking) return;
    const { now, later, back } = asking;
    asking = null;
    $("confirm").hidden = true;
    if (back) back.focus();
    if (choice === "now") now();
    else if (choice === "later") later();
  }

  const RESTART = "Restart Explorer now";
  const RESTART_WARNING = "Restarting closes open folder windows, and the taskbar blinks.";

  function askWinV() {
    const on = $("winv").getAttribute("aria-checked") !== "true";
    ask(on ? "Use Win+V?" : "Give Win+V back to Windows?",
      "Windows Explorer must restart for this. " + RESTART_WARNING, RESTART,
      async () => {
        if (await call("set_win_v", { on })) await call("restart_explorer");
      },
      () => call("set_win_v", { on }));
  }

  function renderPhones() {
    const select = $("phone");
    const chosen = state && state.settings.audio.phone;
    const list = (phones || []).slice();
    if (chosen && !list.some((p) => p.id === chosen.id)) list.unshift(chosen);
    const first = new Option(
      phones === null ? "Looking\u2026" : list.length ? "Choose your phone" : "No paired phone found", "");
    first.disabled = true;
    select.replaceChildren(first, ...list.map((p) => new Option(p.name, p.id)));
    select.value = chosen ? chosen.id : "";
    $("phone-help").textContent = phonesError || "Plays its sound through this PC.";
  }

  /* ---------- Theme ---------- */

  // One choice is saved at a time. Of those made meanwhile (a held arrow key) only the
  // newest is saved after it, and only then is the saved one shown.
  let saving = false;
  let newest = null;

  function renderTheme() {
    if (saving) return;
    for (const radio of document.getElementsByName("theme")) radio.checked = radio.value === state.settings.theme;
  }

  async function chooseTheme(theme) {
    newest = theme;
    if (saving) return;
    saving = true;
    while (newest) {
      const next = newest;
      newest = null;
      await call("set_theme", { theme: next });
    }
    saving = false;
    renderTheme();
  }

  function apply(next) {
    state = next;
    const a = state.settings.audio;
    const s = state.status;
    $("auto").setAttribute("aria-checked", String(a.auto_connect));
    $("paused").setAttribute("aria-checked", String(a.paused));
    $("start").setAttribute("aria-checked", String(state.settings.start_with_windows));
    $("version").textContent = state.version;
    renderTheme();

    $("dot").className = "dot" + (s.kind === "connected" ? " ok" : s.kind === "waiting" || s.kind === "connecting" ? " warn" : "");
    $("status-text").textContent = s.text;
    $("status-sub").textContent = a.phone ? "Bluetooth \u00b7 " + a.phone.name : "";
    $("hint").textContent = s.hint || "";
    $("hint").hidden = !s.hint;

    const action = $("action");
    const label = s.kind === "connected" || s.kind === "connecting" ? "Disconnect"
      : ["waiting", "held", "auto_off", "idle"].includes(s.kind) ? "Connect" : "";
    action.hidden = !label;
    action.textContent = label;
    // For sound that has stopped while the link still says it is open.
    $("reconnect").hidden = s.kind !== "connected";

    const value = $("phone").value;
    if (document.activeElement !== $("phone") || value !== (a.phone ? a.phone.id : "")) renderPhones();

    renderClipboard();
    renderShortcuts();
    renderClaude();
  }

  async function loadPhones() {
    phones = null;
    phonesError = "";
    renderPhones();
    try {
      phones = await invoke("list_phones");
    } catch (e) {
      phones = [];
      phonesError = String(e);
    }
    renderPhones();
  }

  function toggle(id, name) {
    $(id).addEventListener("click", () => {
      const on = $(id).getAttribute("aria-checked") !== "true";
      call("set_option", { name, value: on });
    });
  }

  toggle("auto", "auto_connect");
  toggle("paused", "paused");
  toggle("start", "start_with_windows");

  for (const radio of document.getElementsByName("theme")) {
    radio.addEventListener("change", () => chooseTheme(radio.value));
  }

  function clipSwitch(id, name) {
    $(id).addEventListener("click", () => {
      const value = $(id).getAttribute("aria-checked") !== "true";
      call("set_clipboard_option", { name, value });
    });
  }

  clipSwitch("sync", "sync");
  clipSwitch("phone-clip", "phone_clipboard");
  clipSwitch("mask", "mask_private");
  for (const name of CLAUDE) {
    $("cl-" + name).addEventListener("click", async () => {
      const value = $("cl-" + name).getAttribute("aria-checked") !== "true";
      await call("set_claude", { name, value });
      window.dispatchEvent(new Event("claude-look"));
    });
  }
  document.querySelectorAll("select[data-days]").forEach((s) => {
    s.addEventListener("change", async () => {
      if (!(await call("set_clipboard_option", { name: s.dataset.days, value: Number(s.value) }))) renderClipboard();
    });
  });
  $("max").addEventListener("input", () => { $("max").dataset.typing = "1"; });
  $("max").addEventListener("change", () => saveLimit(typedLimit()));
  $("max").addEventListener("keydown", (e) => {
    if (e.key === "Enter") $("max").blur();
  });
  $("max").addEventListener("blur", () => {
    delete $("max").dataset.typing;
  });
  $("unit").addEventListener("change", () => {
    const unit = $("unit").value;
    const now = state.settings.clipboard.max_mb;
    $("unit").dataset.shown = unit;
    // Changing the unit keeps the amount of data, only the way it is written changes.
    if (unit === "none") return saveLimit(0);
    if (now === 0) return saveLimit(2048);
    $("max").value = String(unit === "gb" ? Math.round((now / 1024) * 100) / 100 : now);
    return undefined;
  });

  $("change").addEventListener("click", () => record(!recording));
  window.addEventListener("keydown", onRecordKey, true);
  window.addEventListener("keyup", (e) => {
    if (e.key === "Meta" || e.key === "OS") metaDown = false;
    if (recording) e.preventDefault();
  }, true);
  window.addEventListener("blur", () => { if (recording) record(false); });

  $("winv").addEventListener("click", askWinV);
  $("restart").addEventListener("click", () => {
    ask("Restart Explorer now?", RESTART_WARNING, RESTART, () => call("restart_explorer"), null);
  });
  $("old-clip-back").addEventListener("click", askOldBack);
  $("old-clip-delete").addEventListener("click", askOldDelete);
  $("after-clip-delete").addEventListener("click", askAfterDelete);
  $("confirm-now").addEventListener("click", () => answer("now"));
  $("confirm-later").addEventListener("click", () => answer("later"));
  $("confirm-cancel").addEventListener("click", () => answer("cancel"));
  document.addEventListener("keydown", (e) => {
    if (!asking) return;
    if (e.key === "Escape") {
      e.preventDefault();
      answer("cancel");
    } else if (e.key === "Tab") {
      // Keep the focus inside the box.
      e.preventDefault();
      const buttons = [...$("confirm").querySelectorAll("button:not([hidden])")];
      const at = buttons.indexOf(document.activeElement);
      buttons[(at + (e.shiftKey ? buttons.length - 1 : 1)) % buttons.length].focus();
    }
  });

  $("phone").addEventListener("change", () => {
    const id = $("phone").value;
    const p = (phones || []).find((x) => x.id === id);
    if (p) call("select_phone", { id: p.id, name: p.name });
  });
  $("action").addEventListener("click", () => {
    call($("action").textContent === "Disconnect" ? "disconnect_now" : "connect_now");
  });
  $("reconnect").addEventListener("click", () => call("reconnect_now"));
  $("refresh").addEventListener("click", loadPhones);
  $("bt-settings").addEventListener("click", () => call("open_bluetooth_settings"));
  $("open-log").addEventListener("click", () => call("open_log_folder"));
  $("min").addEventListener("click", () => appWindow.minimize());
  $("close").addEventListener("click", () => appWindow.close());

  document.querySelectorAll(".side button").forEach((b) => {
    b.addEventListener("click", () => {
      if (recording) record(false);
      document.querySelectorAll(".side button").forEach((x) => {
        const on = x === b;
        x.classList.toggle("on", on);
        if (on) x.setAttribute("aria-current", "page");
        else x.removeAttribute("aria-current");
        $("page-" + x.dataset.page).hidden = !on;
      });
    });
  });

  // No browser behaviour that makes no sense in an app window.
  document.addEventListener("contextmenu", (e) => e.preventDefault());

  (async () => {
    await listen("state", (e) => apply(e.payload));
    apply(await invoke("get_state"));
    // The window stays hidden until every script of the page has run, so that a
    // click on the menu is never lost.
    if (document.readyState === "loading") {
      await new Promise((done) => document.addEventListener("DOMContentLoaded", done, { once: true }));
    }
    await invoke("window_ready");
    await listen("phone-sound", loadSound);
    await loadSound();
    await loadPhones();
    // A phone that drops off the network says nothing, so look again now and then
    // while the row is on screen.
    setInterval(() => {
      if (!document.hidden && sound && !$("page-audio").hidden) loadSound();
    }, 5000);
    // The retry countdown only needs refreshing while this window is visible.
    setInterval(async () => {
      if (!document.hidden && state && state.status.kind === "waiting") apply(await invoke("get_state"));
    }, 1000);
  })().catch(showError);
})();
