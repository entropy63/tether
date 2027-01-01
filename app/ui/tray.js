// Phone controls in the popup window, opened from the icon near the clock. Rust says
// when to show them and when something changed. The one clock here counts the time of a
// song that plays, and only while the window is open.
(() => {
  "use strict";
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  const clip = document.querySelector("main.pop");
  const tray = $("tray");

  let state = null;
  let dragging = false;
  let note = "";
  let shownId = null; // stays the same while the window is open, whatever plays or connects
  let asks = 0; // numbers the questions: only the answer to the last one counts
  let drawn = ""; // what is in that list
  let list = ""; // the list that is open: "devices", "send" or none

  let told = 0; // when that state came, on this page's clock
  let art = { id: "", src: "" }; // the one picture that is kept, while the window is open
  let tick = 0;

  const shown = () => !tray.hidden;

  function say(text) {
    note = text;
    $("t-note").textContent = text;
    $("t-note").hidden = !text;
    if (shown() && state) fit();
  }

  // Words that name a device are only for two or more.
  const several = () => !!state.devices && state.devices.length > 1;

  // Why the phone cannot be told anything, or "".
  function away() {
    if (!state.paired) return "Pair your phone in Settings.";
    if (!state.connected) return (state.name || "Your phone") + " is not connected.";
    return "";
  }

  // The filled part of the volume bar.
  const fill = () => $("t-vol").style.setProperty("--fill", $("t-vol").value + "%");

  // The window is as tall as what is in it: tell Rust when that changes.
  let height = 0;
  function fit() {
    const last = $("t-history").getBoundingClientRect().bottom;
    const next = Math.ceil(last + tray.scrollTop + 15); // padding and border
    if (next === height) return;
    height = next;
    invoke("tray_fit", { height }).catch(() => {});
  }

  // A file on its way: how far, and the button that stops or dismisses it.
  function showSend(send) {
    $("t-file").hidden = !send;
    if (!send) return;
    const open = send.state === "waiting" || send.state === "moving";
    const percent = send.total ? Math.floor((100 * send.done) / send.total) : 0;
    const name = send.name;
    const to = send.to ? " to " + send.to : "";
    const wait = (send.to ? send.there : state.connected) ? ""
      : "Waiting for " + (send.to || "the phone") + " to come back";
    $("t-file-text").textContent = {
      waiting: wait || "Sending " + name + to,
      moving: wait || "Sending " + name + to + ", " + percent + "%",
      done: "Sent " + name + to,
      cancelled: "Stopped sending " + name,
      failed: name + " could not be read",
    }[send.state];
    $("t-file-stop").textContent = open ? "Cancel" : "OK";
    $("t-file-bar").hidden = !open;
    $("t-file-bar").value = percent;
  }

  function rows(devices, second, pick) {
    // Made again only when it differs: a press that is under way must not lose its button.
    const key = JSON.stringify([list, shownId, devices]);
    if (key === drawn) return;
    drawn = key;
    const at = [...$("t-devices-rows").children].indexOf(document.activeElement);
    $("t-devices-rows").replaceChildren(...devices.map((d) => {
      const b = document.createElement("button");
      b.type = "button";
      const name = document.createElement("span");
      name.textContent = d.name;
      const small = document.createElement("small");
      small.textContent = second(d);
      b.append(name, small);
      if (list === "devices") b.setAttribute("aria-pressed", String(d.id === shownId));
      b.addEventListener("click", () => pick(d));
      return b;
    }));
    // Drawn again while the keyboard was in it.
    if (at >= 0) $("t-devices-rows").children[Math.min(at, devices.length - 1)].focus();
  }

  const there = (d) => (d.connected ? "Connected" : "Not connected");
  const gets = (d) => (d.connected ? "Connected" : "Gets it when it is back");

  function renderList() {
    if (!several()) list = "";
    $("t-devices").hidden = !list;
    $("t-pick").setAttribute("aria-expanded", String(list === "devices"));
    const sends = list === "send";
    $("t-devices").setAttribute("aria-label", sends ? "Send to" : "Devices");
    $("t-devices-title").textContent = sends ? "Send to" : "";
    $("t-devices-title").hidden = $("t-devices-cancel").hidden = !sends;
    if (list === "devices") rows(state.devices, there, (d) => choose(d.id));
    // The one shown comes first.
    const first = (d) => (d.id === shownId ? 0 : 1);
    if (sends) rows([...state.devices].sort((a, b) => first(a) - first(b)), gets, sendTo);
  }

  function open(which) {
    const had = $("t-devices").contains(document.activeElement);
    const from = list === "send" ? "t-send" : "t-pick";
    list = which;
    renderList();
    if (list) ($("t-devices-rows").querySelector("[aria-pressed=true]") || $("t-devices-rows").firstChild).focus();
    else if (had) $(from).focus();
    fit();
  }

  // Closed without a choice.
  function leave(next = "") {
    const sends = list === "send";
    open(next);
    if (sends) run("tray_send_to", { id: null });
  }

  async function sendTo(device) {
    open("");
    if ((await run("tray_send_to", { id: device.id })) === "transfer") tap("On " + device.name);
  }

  const tap = (where) => say(where + ", open Tether, Clipboard, and tap Transfer.");

  async function choose(id) {
    asks += 1; // an answer on its way is about the one before
    shownId = id;
    open("");
    await run("tray_choose", { id });
    // It is shown also when it could not be saved.
    if (note) await load();
  }

  // 1:24, or 1:02:03 from an hour on.
  function clock(ms) {
    const s = Math.floor(ms / 1000);
    const two = (n) => String(n).padStart(2, "0");
    const hours = Math.floor(s / 3600);
    return hours ? hours + ":" + two(Math.floor(s / 60) % 60) + ":" + two(s % 60) : Math.floor(s / 60) + ":" + two(s % 60);
  }

  // Where the song is by now. It calls itself again at the next second, while it is seen.
  function time() {
    clearTimeout(tick);
    const song = state && state.song;
    if (!shown() || document.hidden || !song || !song.length_ms || song.position_ms == null) return;
    const runs = song.playing && song.speed > 0;
    const gone = runs ? ((performance.now() - told) * song.speed) / 100 : 0;
    const at = Math.min(song.length_ms, song.position_ms + gone);
    $("t-bar").style.setProperty("--at", (100 * at) / song.length_ms + "%");
    $("t-at").textContent = clock(at);
    $("t-length").textContent = clock(song.length_ms);
    $("t-time").setAttribute("aria-label", clock(at) + " of " + clock(song.length_ms));
    if (runs && at < song.length_ms) tick = setTimeout(time, Math.max(50, ((1000 - (at % 1000)) * 100) / song.speed));
  }

  // What the phone plays, if it tells. Without a song the card is as it always was.
  function showSong(song) {
    $("t-song").hidden = !song;
    if (song) {
      $("t-title").textContent = song.title;
      $("t-by").textContent = song.artist;
      $("t-by").hidden = !song.artist;
      $("t-time").hidden = !song.length_ms || song.position_ms == null;
    }
    const src = song && song.picture && song.picture === art.id ? art.src : "";
    if (src && $("t-art").getAttribute("src") !== src) $("t-art").src = src;
    if (!src) $("t-art").removeAttribute("src");
    $("t-art").hidden = !src;
    $("t-media").classList.toggle("on-art", !!src);
    time();
  }

  // The PC has the picture and this page does not.
  async function fetchArt() {
    const song = state.song;
    if (!song || !song.here || song.picture === art.id) return;
    const { id } = state;
    const src = await invoke("tray_picture", { id, picture: song.picture }).catch(() => null);
    // Another song meanwhile, or closed: nothing of it stays.
    if (!src || !shown() || !state || state.id !== id || !state.song || state.song.picture !== song.picture) return;
    art = { id: song.picture, src };
    showSong(state.song);
    fit();
  }

  function forgetArt() {
    clearTimeout(tick);
    art = { id: "", src: "" };
    $("t-art").removeAttribute("src");
  }

  function render() {
    if (!state || !shown()) return;
    $("t-pick").hidden = !several();
    renderList();
    $("t-playing").hidden = !state.playing;
    $("t-playing-text").textContent = state.playing ? state.playing.name + " is playing." : "";
    $("t-ring-text").textContent = several() ? "Ring " + state.name : "Ring my phone";
    const why = away();
    $("t-name").textContent = state.name || "No phone paired";
    $("t-dot").className = "dot" + (state.connected ? " ok" : "");
    const battery = state.battery == null ? "" : " \u00b7 Battery " + state.battery + "%";
    $("t-state").textContent = (state.connected ? "Connected" : "Not connected") + battery;

    const media = state.media;
    const usable = !why && !!media;
    for (const id of ["t-prev", "t-play", "t-next", "t-mute", "t-vol"]) $(id).disabled = !usable;
    $("t-play-icon").setAttribute("href", usable && media.playing ? "#i-pause" : "#i-play");
    $("t-play").setAttribute("aria-label", usable && media.playing ? "Pause" : "Play");
    const muted = usable && media.muted;
    $("t-mute").setAttribute("aria-pressed", String(muted));
    $("t-mute").setAttribute("aria-label", muted ? "Unmute" : "Mute");
    $("t-mute-icon").setAttribute("href", muted ? "#i-muted" : "#i-sound");
    if (!dragging) $("t-vol").value = String(usable ? media.volume : 0);
    $("t-pct").textContent = usable ? $("t-vol").value + "%" : "";
    fill();
    const hint = why || (media ? "" : "Tether on " + (state.name || "your phone") + " has not said it can be controlled.");
    $("t-why").textContent = hint;
    $("t-why").hidden = !hint;

    showSong(usable ? state.song : null);

    const audio = state.audio;
    $("t-audio").disabled = !audio.chosen;
    $("t-audio").setAttribute("aria-checked", String(audio.chosen && !audio.paused));
    $("t-audio-state").textContent = !audio.chosen ? "Choose your phone in Settings"
      : (audio.device ? audio.device + ": " : "") + audio.text;
    $("t-reconnect").hidden = !audio.can_reconnect;

    $("t-sync").setAttribute("aria-checked", String(state.sync));
    $("t-sync-state").textContent = !state.sync ? "Off" : state.connected ? "On"
      : "On, waiting for " + (several() ? state.name : "the phone");

    $("t-ring").disabled = !!why;
    // A file goes through the shared history, so it needs sync and a phone; with several,
    // the one that is shown need not be the one that gets it.
    $("t-send").disabled = (!several() && !!why) || !state.sync;
    $("t-send").title = !state.sync ? "Turn on clipboard sync to send files" : "";
    showSend(state.send);
    window.trayCamera(state.camera);
    say(note);
    fit();
  }

  async function load() {
    const mine = ++asks;
    const next = await invoke("tray_state", { id: shownId });
    if (mine !== asks) return;
    state = next;
    told = performance.now();
    shownId = state.id || null;
    render();
    if (shown()) fetchArt();
  }

  async function run(command, args) {
    say("");
    try {
      const answer = await invoke(command, args);
      await load();
      return answer;
    } catch (e) {
      say(String(e));
      return undefined;
    }
  }

  const media = (action) => run("phone_sound_do", { id: shownId, action });

  $("t-prev").addEventListener("click", () => media({ do: "previous" }));
  $("t-play").addEventListener("click", () => media({ do: "play_pause" }));
  $("t-next").addEventListener("click", () => media({ do: "next" }));
  $("t-mute").addEventListener("click", () => media({ do: "set_muted", muted: !state.media.muted }));
  // Shown while it moves, sent when it is let go (or with each arrow key).
  $("t-vol").addEventListener("input", () => {
    dragging = true;
    $("t-pct").textContent = $("t-vol").value + "%";
    fill();
  });
  $("t-vol").addEventListener("change", () => {
    dragging = false;
    media({ do: "set_volume", percent: Number($("t-vol").value) });
  });
  $("t-audio").addEventListener("click", () =>
    run("set_option", { name: "paused", value: $("t-audio").getAttribute("aria-checked") === "true" }));
  $("t-reconnect").addEventListener("click", () => run("reconnect_now"));
  $("t-sync").addEventListener("click", () =>
    run("set_clipboard_option", { name: "sync", value: $("t-sync").getAttribute("aria-checked") !== "true" }));
  $("t-ring").addEventListener("click", async () => {
    const name = several() ? state.name : "";
    if ((await run("phones_ring", { id: state.id })) === true) say("Ringing " + (name || "your phone") + ".");
    else if (!note) say((name || "The phone") + " could not be rung.");
  });
  $("t-send").addEventListener("click", async () => {
    const answer = await run("tray_send_file");
    if (answer === "transfer") tap("On your phone");
    if (answer === "choose") open("send");
  });
  $("t-file-stop").addEventListener("click", () => run("tray_stop_send"));
  $("t-pick").addEventListener("click", () => leave(list === "devices" ? "" : "devices"));
  $("t-devices-cancel").addEventListener("click", () => leave());
  $("t-playing-show").addEventListener("click", () => choose(state.playing.id));
  $("t-settings").addEventListener("click", () => run("tray_settings"));
  $("t-history").addEventListener("click", () => run("tray_history"));

  document.addEventListener("keydown", (e) => {
    if (shown() && e.key === "Escape") {
      e.preventDefault();
      if (list) leave();
      else invoke("popup_hide");
    }
  });

  // From the camera's own view (camera.js), with its height.
  document.addEventListener("tray-back", () => {
    height = 0;
    load();
  });

  function view(phone) {
    tray.hidden = !phone;
    if (!phone) forgetArt();
    clip.hidden = phone;
    document.body.classList.toggle("tray-mode", phone);
  }

  (async () => {
    await listen("tray-show", async () => {
      dragging = false;
      note = "";
      shownId = null;
      list = "";
      height = 0;
      view(true);
      await load();
      // No control is picked out until the keyboard is used: Tab starts from here.
      tray.focus({ preventScroll: true });
      invoke("popup_ready").catch(() => {});
    });
    // Sent when the popup is hidden: the history is what opens next by shortcut.
    await listen("popup-open", () => view(false));
    await listen("popup-show", () => {
      view(false);
      // Its own handler ran while the history was still hidden.
      $("q").focus();
    });
    const changed = () => {
      if (shown() && !document.hidden) load();
    };
    await listen("tray-changed", changed);
    await listen("camera", changed);
  })();
})();
