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

  function showError(err) {
    $("error").textContent = String(err);
    $("error").hidden = false;
  }

  async function call(cmd, args) {
    $("error").hidden = true;
    try {
      const next = await invoke(cmd, args);
      if (next && next.settings) apply(next);
    } catch (e) {
      showError(e);
    }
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

  function apply(next) {
    state = next;
    const a = state.settings.audio;
    const s = state.status;
    $("auto").setAttribute("aria-checked", String(a.auto_connect));
    $("paused").setAttribute("aria-checked", String(a.paused));
    $("start").setAttribute("aria-checked", String(state.settings.start_with_windows));
    $("version").textContent = state.version;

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

    const value = $("phone").value;
    if (document.activeElement !== $("phone") || value !== (a.phone ? a.phone.id : "")) renderPhones();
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

  $("phone").addEventListener("change", () => {
    const id = $("phone").value;
    const p = (phones || []).find((x) => x.id === id);
    if (p) call("select_phone", { id: p.id, name: p.name });
  });
  $("action").addEventListener("click", () => {
    call($("action").textContent === "Disconnect" ? "disconnect_now" : "connect_now");
  });
  $("refresh").addEventListener("click", loadPhones);
  $("bt-settings").addEventListener("click", () => call("open_bluetooth_settings"));
  $("open-log").addEventListener("click", () => call("open_log_folder"));
  $("min").addEventListener("click", () => appWindow.minimize());
  $("close").addEventListener("click", () => appWindow.close());

  document.querySelectorAll(".side button").forEach((b) => {
    b.addEventListener("click", () => {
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
    await invoke("window_ready");
    await loadPhones();
    // The retry countdown only needs refreshing while this window is visible.
    setInterval(async () => {
      if (!document.hidden && state && state.status.kind === "waiting") apply(await invoke("get_state"));
    }, 1000);
  })().catch(showError);
})();
