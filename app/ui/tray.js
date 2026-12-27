// Phone controls in the popup window, opened from the icon near the clock. Rust says
// when to show them and when something changed; nothing here runs on a timer.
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

  const shown = () => !tray.hidden;

  function say(text) {
    note = text;
    $("t-note").textContent = text;
    $("t-note").hidden = !text;
    if (shown() && state) fit();
  }

  // Why the phone cannot be told anything, or "".
  function away() {
    if (!state.paired) return "Pair your phone in Settings.";
    if (!state.connected) return "Phone not connected.";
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
    $("t-file-text").textContent = {
      waiting: state.connected ? "Sending " + name : "Waiting for the phone to come back",
      moving: state.connected ? "Sending " + name + ", " + percent + "%" : "Waiting for the phone to come back",
      done: "Sent " + name,
      cancelled: "Stopped sending " + name,
      failed: name + " could not be read",
    }[send.state];
    $("t-file-stop").textContent = open ? "Cancel" : "OK";
    $("t-file-bar").hidden = !open;
    $("t-file-bar").value = percent;
  }

  function render() {
    if (!state || !shown()) return;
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
    const hint = why || (media ? "" : "The phone app has not said it can be controlled.");
    $("t-why").textContent = hint;
    $("t-why").hidden = !hint;

    const audio = state.audio;
    $("t-audio").disabled = !audio.chosen;
    $("t-audio").setAttribute("aria-checked", String(audio.chosen && !audio.paused));
    $("t-audio-state").textContent = audio.chosen ? audio.text : "Choose your phone in Settings";
    $("t-reconnect").hidden = !audio.can_reconnect;

    $("t-sync").setAttribute("aria-checked", String(state.sync));
    $("t-sync-state").textContent = !state.sync ? "Off" : state.connected ? "On" : "On, waiting for the phone";

    $("t-ring").disabled = !!why;
    // A file goes through the shared history, so it needs sync and a phone.
    $("t-send").disabled = !!why || !state.sync;
    $("t-send").title = !state.sync ? "Turn on clipboard sync to send files" : "";
    showSend(state.send);
    say(note);
    fit();
  }

  async function load() {
    state = await invoke("tray_state");
    render();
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

  const media = (action) => run("phone_sound_do", { action });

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
    if ((await run("phones_ring", { id: state.id })) === true) say("Ringing your phone.");
    else if (!note) say("The phone could not be rung.");
  });
  $("t-send").addEventListener("click", async () => {
    if ((await run("tray_send_file")) === "transfer") say("On your phone, open Tether, Clipboard, and tap Transfer.");
  });
  $("t-file-stop").addEventListener("click", () => run("tray_stop_send"));
  $("t-settings").addEventListener("click", () => run("tray_settings"));
  $("t-history").addEventListener("click", () => run("tray_history"));

  document.addEventListener("keydown", (e) => {
    if (shown() && e.key === "Escape") {
      e.preventDefault();
      invoke("popup_hide");
    }
  });

  function view(phone) {
    tray.hidden = !phone;
    clip.hidden = phone;
    document.body.classList.toggle("tray-mode", phone);
  }

  (async () => {
    await listen("tray-show", async () => {
      dragging = false;
      note = "";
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
    await listen("tray-changed", () => {
      if (shown() && !document.hidden) load();
    });
  })();
})();
