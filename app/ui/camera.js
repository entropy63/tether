"use strict";
// A phone or tablet as the PC's webcam: the group "Camera" on the Phones page, and the line and the
// view in the popup near the clock. The app decides everything; this shows its answer and sends the
// person's choices back (docs/camera-page.md). Names are set as text, never as HTML.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);

  /* ---------- for both pages ---------- */

  const quality = (lines) => (lines === 2160 ? "4K" : lines + "p");
  const times = (hundredths) => Math.round(hundredths / 10) / 10 + "x";
  const kind = (device) => (device.tablet ? "tablet" : "phone");
  const DOTS = { on: "ok", ready: "ok", away: "warn" };
  const SEES_LATER = "The app sees it after you open the camera again.";
  const OLD_PART = "60 needs a small update of the camera part. Windows asks once.";

  // Text, written only when it changes: a screen reader would say it again. A "%" in it is the name
  // of a device, which may run the other way.
  function put(node, text, name = "") {
    const [before, after] = text.split("%");
    if (node.textContent === (after === undefined ? text : before + name + after)) return;
    if (after === undefined) {
      node.textContent = text;
      return;
    }
    const bdi = document.createElement("bdi");
    bdi.textContent = name;
    node.replaceChildren(before, bdi, after);
  }

  function dot(node, stands) {
    node.className = DOTS[stands] ? "dot " + DOTS[stands] : "dot";
  }

  // The camera view of the app, and the commands that give a new one.
  function desk(draw) {
    let sent = 0; // numbers the questions, so a late answer cannot undo a newer one
    let taken = 0;
    const me = {
      view: null,
      error: "",
      get chosen() {
        return me.view.devices.find((d) => d.id === me.view.chosen) || null;
      },
      take(view) {
        taken = ++sent;
        me.view = view;
      },
      async ask(command, args) {
        const mine = ++sent;
        const quiet = command === "camera_state";
        if (!quiet) me.error = "";
        let missed = false; // what became of a command is not known here
        try {
          const view = await invoke(command, args);
          if (mine > taken) {
            taken = mine;
            me.view = view;
          } else missed = !quiet;
        } catch (e) {
          if (!quiet) me.error = String(e);
          missed = !quiet;
        }
        if (missed) await me.ask("camera_state");
        else if (me.view) draw();
      },
      // A change to the device that the person sees.
      tell: (command, args) => me.ask(command, { device: me.view.chosen, ...args }),
    };
    return me;
  }

  // One out of several, as radio buttons that look like buttons. `all`: value and word of each.
  function choices(box, all, now, press) {
    const key = JSON.stringify(all);
    if (box.dataset.key !== key) {
      const at = [...box.children].findIndex((l) => l.contains(document.activeElement));
      box.dataset.key = key;
      box.replaceChildren(...all.map(([value, word]) => {
        const label = document.createElement("label");
        label.className = "bt";
        const input = document.createElement("input");
        input.type = "radio";
        input.name = box.id;
        input.value = value;
        // Not "change": a lens that is chosen already can be pressed to go back to its zoom.
        input.addEventListener("click", () => {
          const was = box.dataset.now;
          box.dataset.now = value;
          press(value, was === value);
        });
        label.append(input, word);
        return label;
      }));
      if (at >= 0) box.children[Math.min(at, all.length - 1)].firstChild.focus();
    }
    box.dataset.now = now;
    for (const label of box.children) label.firstChild.checked = label.firstChild.value === String(now);
  }

  // Side, lens and quality: only what there is to choose.
  function lensAndQuality(cam, sides, bar, lenses, sizes) {
    const c = cam.view.controls;
    const twoSides = !!c && c.sides.length > 1;
    const manyLenses = !!c && c.lenses.length > 1;
    sides.hidden = !twoSides;
    lenses.hidden = !manyLenses;
    bar.hidden = !twoSides || !manyLenses;
    if (twoSides) {
      choices(sides, [["front", "Front"], ["back", "Back"]], c.front ? "front" : "back", (side, same) => {
        if (!same) cam.tell("camera_side", { front: side === "front" });
      });
    }
    if (manyLenses) {
      choices(lenses, c.lenses.map((l) => [l.id, times(l.zoom)]), c.lens, (lens, same) => {
        // While the device changes the lens by itself, a lens is a zoom to go to.
        if (!same || cam.view.controls.auto) cam.tell("camera_lens", { lens });
      });
    }
    if (c) {
      choices(sizes, c.qualities.map((lines) => [String(lines), quality(lines)]), String(c.quality), (lines, same) => {
        if (!same) cam.tell("camera_quality", { lines: Number(lines) });
      });
    }
    return twoSides || manyLenses;
  }

  // Pictures a second: `id` is the row, and its parts begin with it. What goes with what, such as 60 with
  // smaller pictures, the app decides.
  function rates(cam, id, free) {
    const { view } = cam;
    const c = view.controls;
    const some = !!c && c.rates.length > 1;
    $(id).hidden = !some;
    if (!some) return;
    choices($(id + "-pick"), c.rates.map((rate) => [String(rate), rate ? String(rate) : "Auto"]), String(c.rate), (rate, same) => {
      if (!same) cam.tell("camera_rate", { rate: Number(rate) });
    });
    put($(id + "-limit"), c.rate_most ? c.rate + " works up to " + quality(c.rate_most) + "." : "");
    $(id + "-old").hidden = !view.update;
    $(id + "-update").setAttribute("aria-disabled", String(!free));
  }
  const oldPart = (id) => `<div class="cam-old" id="${id}-old" hidden><small id="${id}-why">${OLD_PART}</small>` +
    `<button type="button" class="bt" id="${id}-update" aria-describedby="${id}-why">Update</button></div>`;

  /* ---------- Settings, Phones, Camera ---------- */

  function settings(root) {
    const WARNING = "Windows will ask. Other cameras of this PC may stop for a moment.";
    root.innerHTML = `
      <h2>Camera</h2>
      <p class="banner-note" id="cam-problem" role="status" hidden></p>
      <div class="set">
        <div class="fr">
          <span id="l-cam">Use a phone or tablet as a webcam<small>PC apps can turn on its camera, at home. It must be on in Tether on that device too.</small></span>
          <div class="r"><button type="button" class="sw" role="switch" id="cam-on" aria-labelledby="l-cam"></button></div>
        </div>
        <div class="fr" id="cam-busy" role="status" hidden><span>Waiting for Windows<small>Answer its question to go on. It may be behind this window.</small></span></div>
        <div class="fr" id="cam-which" hidden><span id="l-cam-which">Which one is the camera<small>Only this one is asked, until you choose another.</small></span></div>
        <div id="cam-devices" role="radiogroup" aria-labelledby="l-cam-which" hidden></div>
        <div class="fr" id="cam-one" hidden>
          <span><span class="st"><span class="dot" id="cam-one-dot"></span><span id="cam-one-title" role="status"></span></span><small id="cam-one-text"></small></span>
          <div class="r"><button type="button" class="bt" id="cam-flip">Flip</button></div>
        </div>
        <div class="fr cam-lens" id="cam-lens" hidden>
          <span>Lens</span>
          <div class="r">
            <div class="cam-pick" id="cam-sides" role="radiogroup" aria-label="Front or back"></div><i class="bar" id="cam-bar"></i>
            <div class="cam-pick" id="cam-lenses" role="radiogroup" aria-label="Lens"></div>
          </div>
        </div>
        <div class="fr cam-quality" id="cam-quality" hidden>
          <span>Quality<small>Higher: more heat, battery and data. An app that asks for less gets less.</small></span>
          <div class="cam-pick" id="cam-sizes" role="radiogroup" aria-label="Quality"></div>
          <small class="say" id="cam-reopen" role="status"></small>
        </div>
        <div class="fr cam-quality" id="cam-rate" hidden>
          <span>Frames per second<small>Auto slows down in a dim room for a brighter picture.</small></span>
          <div class="cam-pick" id="cam-rate-pick" role="radiogroup" aria-label="Frames per second"></div>
          <small class="say" id="cam-rate-limit" role="status"></small>
          ${oldPart("cam-rate")}
        </div>
        <div class="fr" id="cam-ask" role="group" aria-labelledby="cam-ask-title" aria-describedby="cam-ask-text" hidden>
          <span><span id="cam-ask-title"></span><small id="cam-ask-text"></small></span>
          <div class="r"><button type="button" class="bt" id="cam-ask-no">Cancel</button><button type="button" class="bt pri" id="cam-ask-yes" aria-describedby="cam-ask-text"></button></div>
        </div>
      </div>
      <p class="links" id="cam-gone" hidden>The camera part is installed on this PC. <button type="button" class="link" id="cam-remove">Remove the camera</button></p>
      <p class="note" id="cam-about-gone" hidden>${WARNING}</p>
      <p class="note" id="cam-place" hidden></p>
      <p class="note" id="cam-note" role="status" hidden></p>
      <p class="note err" id="cam-error" role="alert" hidden></p>`;

    const ASKS = {
      install: ["Windows will ask you to allow this once",
        "Tether puts one file in Program Files, where only administrators can change it, and tells Windows about it.", "Continue"],
      remove: ["Remove the camera?", WARNING, "Remove"],
    };
    let onPage = false;
    let asking = null; // "install" or "remove": what is asked before Windows asks
    let working = false; // the switch or removing has no answer yet
    const cam = desk(draw);

    const locked = () => working || !!cam.view.busy;
    const flip = () => cam.tell("camera_side", { front: !cam.view.controls.front });
    const canFlip = (d) => cam.view.using && d.stands === "on" && d.id === cam.view.chosen
      && !!cam.view.controls && cam.view.controls.sides.length > 1;

    function stands(d) {
      const { view } = cam;
      const kept = d.id === view.chosen && view.controls;
      // An app waits for it, and may go on waiting: for a tap on the phone, say.
      const ready = d.id === view.chosen && view.sees ? ". The app shows: " + view.sees : "";
      return {
        on: "On. " + (view.sees ? "The app shows: " + view.sees : "An app on this PC is using its camera."),
        ready: "Ready" + ready,
        off: "Off on the " + kind(d),
        away: "Not at home, or switched off" + (kept ? ". Your choices below are kept." : ""),
        old: "Update Tether on the " + kind(d),
      }[d.stands];
    }

    function row(d) {
      const line = document.createElement("div");
      line.className = "fr";
      line.innerHTML = `<label><input type="radio" name="cam-device"><span><bdi class="name"></bdi><small class="st"><span class="dot"></span><span class="how"></span></small></span></label>
        <div class="r"><button type="button" class="bt">Flip</button></div>`;
      line.querySelector(".name").textContent = d.name;
      line.querySelector("input").addEventListener("change", () => cam.ask("camera_choose", { id: d.id }));
      line.querySelector("button").addEventListener("click", flip);
      return line;
    }

    function devices() {
      const box = $("cam-devices");
      const all = cam.view.devices;
      const key = JSON.stringify(all.map((d) => [d.id, d.name]));
      if (box.dataset.key !== key) {
        box.dataset.key = key;
        box.replaceChildren(...all.map(row));
      }
      all.forEach((d, i) => {
        const line = box.children[i];
        line.querySelector("input").checked = d.id === cam.view.chosen;
        dot(line.querySelector(".dot"), d.stands);
        put(line.querySelector(".how"), stands(d));
        line.querySelector(".r").hidden = !canFlip(d);
      });
    }

    // With one device there is nothing to choose: how it stands, and what to do.
    function one(d) {
      const about = !d ? ["No phone or tablet is paired", "Pair one above, then turn on PC camera in Tether on it, in Settings."] : {
        on: ["On", cam.view.sees ? "The app shows: " + cam.view.sees : "An app on this PC is using the camera of %."],
        ready: ["Ready", cam.view.sees ? "The app shows: " + cam.view.sees : "% turns on when an app opens \u201cTether phone camera\u201d."],
        off: ["Off on the " + kind(d), "Turn on PC camera in Tether on %, in Settings."],
        away: ["Not at home, or switched off", cam.view.controls ? "Your choices below are kept." : "% has to be at home, with Tether on."],
        old: ["Update Tether on the " + kind(d), "The one on % does not know the camera yet."],
      }[d.stands];
      dot($("cam-one-dot"), d ? d.stands : "");
      put($("cam-one-title"), about[0]);
      put($("cam-one-text"), about[1], d ? d.name : "");
      $("cam-flip").parentElement.hidden = !d || !canFlip(d);
    }

    // The chosen one is away and another is there: that one is not used in its place.
    function place() {
      const { chosen } = cam;
      const ready = cam.view.devices.filter((d) => d.stands === "ready");
      const shown = cam.view.on && !!chosen && chosen.stands === "away" && ready.length > 0;
      $("cam-place").hidden = !shown;
      if (!shown) return;
      const [other] = ready;
      if (ready.length > 1) put($("cam-place"), "No other one is asked in its place. Choose one here if you want it.");
      else {
        const who = other.tablet === chosen.tablet ? "%" : "The " + kind(other);
        put($("cam-place"), who + " is not asked in its place. Choose it here if you want it.", other.name);
      }
    }

    function line(id, text) {
      $(id).hidden = !text;
      put($(id), text || "");
    }

    function draw() {
      const { view } = cam;
      const held = root.contains(document.activeElement) ? document.activeElement : null;
      root.hidden = !view.possible;
      if (!view.possible) return;
      if (locked() || (asking === "install" && view.installed) || (asking === "remove" && !view.installed)) asking = null;
      const several = view.devices.length > 1;
      $("cam-on").setAttribute("aria-checked", String(view.on));
      $("cam-on").setAttribute("aria-disabled", String(locked()));
      $("cam-busy").hidden = !view.busy;
      $("cam-which").hidden = $("cam-devices").hidden = !view.on || !several;
      $("cam-one").hidden = !view.on || several;
      if (view.on) {
        if (several) devices();
        else one(view.devices[0]);
      }
      const some = lensAndQuality(cam, $("cam-sides"), $("cam-bar"), $("cam-lenses"), $("cam-sizes"));
      $("cam-lens").hidden = !view.on || !some;
      $("cam-quality").hidden = !view.on || !view.controls;
      put($("cam-reopen"), view.reopen ? SEES_LATER : "");
      rates(cam, "cam-rate", !locked());
      if (!view.on) $("cam-rate").hidden = true;
      place();

      $("cam-ask").hidden = !asking;
      if (asking) {
        const [title, text, yes] = ASKS[asking];
        put($("cam-ask-title"), title);
        put($("cam-ask-text"), text);
        put($("cam-ask-yes"), yes);
      }
      $("cam-gone").hidden = !view.installed;
      $("cam-remove").disabled = locked();
      $("cam-about-gone").hidden = !view.installed || view.on || asking === "remove";
      line("cam-problem", view.problem);
      line("cam-note", view.note);
      line("cam-error", cam.error);
      // What had the keyboard is gone.
      if (held && (!held.isConnected || !held.offsetParent || held.disabled)) $("cam-on").focus();
    }

    async function work(command, args) {
      working = true;
      asking = null;
      cam.error = "";
      draw();
      await cam.ask(command, args);
      working = false;
      draw();
    }

    function question(what) {
      asking = asking === what ? null : what;
      draw();
      // Windows asks once more before it adds anything; nothing asks again before the camera goes.
      if (asking) $(what === "install" ? "cam-ask-yes" : "cam-ask-no").focus();
    }

    $("cam-on").addEventListener("click", () => {
      if (locked()) return;
      const { on, installed } = cam.view;
      if (!on && !installed) question("install");
      else work("camera_switch", { on: !on, install: false });
    });
    $("cam-remove").addEventListener("click", () => question("remove"));
    $("cam-ask-no").addEventListener("click", () => {
      const back = asking === "install" ? "cam-on" : "cam-remove";
      asking = null;
      draw();
      $(back).focus();
    });
    $("cam-ask-yes").addEventListener("click", () => {
      if (asking === "install") work("camera_switch", { on: true, install: true });
      else work("camera_remove");
    });
    $("cam-flip").addEventListener("click", flip);
    // What Windows will ask is said beside the button.
    $("cam-rate-update").addEventListener("click", () => {
      if (!locked()) work("camera_update");
    });

    const refresh = () => {
      if (onPage && !document.hidden) cam.ask("camera_state");
    };
    document.querySelectorAll(".side button").forEach((b) => b.addEventListener("click", () => {
      onPage = b.id === "nav-phones";
      asking = null;
      cam.error = "";
      refresh();
    }));
    document.addEventListener("visibilitychange", refresh);
    listen("camera", refresh);
  }

  /* ---------- The popup: a line, and a view of its own ---------- */

  function popup(line) {
    const GAP = 50; // the phone hears of a zoom or a place at most 20 times a second
    const FADE = 4000; // how long the words stay on the picture
    const REST = 500; // after an answer without a picture
    const HEAD = 8; // in front of each picture: its number, then the rate and the lines of the video
    const NO_RATE = 0xffff;
    const SECOND = 950; // the rate is written so often; a little less, as an answer without a picture takes a second
    const icon = (name, size) => `<svg width="${size}" height="${size}" aria-hidden="true"><use href="#i-${name}"/></svg>`;
    const cap = (key) => `<span class="key">${key}</span>`;

    line.innerHTML = `
      <svg class="sprite" aria-hidden="true">
        <symbol id="i-cam" viewBox="0 0 24 24"><rect x="3" y="7" width="18" height="12.5" rx="2.5"/><path d="M8.5 7l1.3-2.5h4.4L15.5 7"/><circle cx="12" cy="13.2" r="3.2"/></symbol>
        <symbol id="i-move" viewBox="0 0 24 24"><path d="M12 4v16M4 12h16M9.5 6.5L12 4l2.5 2.5M9.5 17.5L12 20l2.5-2.5M6.5 9.5L4 12l2.5 2.5M17.5 9.5L20 12l-2.5 2.5"/></symbol>
        <symbol id="i-right" viewBox="0 0 24 24"><path d="M9.5 6l6 6-6 6"/></symbol>
        <symbol id="i-back" viewBox="0 0 24 24"><path d="M14.5 6l-6 6 6 6"/></symbol>
        <symbol id="i-minus" viewBox="0 0 24 24"><path d="M5 12h14"/></symbol>
      </svg>
      <button type="button" class="cam-line" id="cam-line"><span class="cam-badge">${icon("cam", 18)}</span><span class="cam-text">Camera <small class="st"><span class="dot" id="cam-line-dot"></span><span id="cam-line-text"></span></small></span>${icon("right", 18)}</button>`;

    const section = document.createElement("section");
    section.className = "tray cam-view";
    section.id = "cam-view";
    section.tabIndex = -1;
    section.hidden = true;
    section.setAttribute("aria-label", "Camera");
    section.innerHTML = `
      <header>
        <button type="button" class="round" id="cv-back" aria-label="Back" title="Back">${icon("back", 20)}</button>
        <div class="who">
          <h1>Camera</h1>
          <p class="st"><span class="dot" id="cv-dot"></span><span id="cv-state" role="status"></span><button type="button" class="pick" id="cv-pick" aria-label="Choose the camera" aria-expanded="false" aria-controls="cv-devices">${icon("down", 16)}</button></p>
        </div>
      </header>
      <div class="card cam-devs" id="cv-devices" role="group" aria-label="Devices" hidden></div>
      <p class="banner" id="cv-problem" role="status" hidden></p>
      <div class="cam-picture" id="cv-picture" role="application" tabindex="0" aria-describedby="cv-hint cv-coming-hint">
        <canvas id="cv-canvas" width="640" height="360" aria-hidden="true"></canvas>
        <span class="cam-words" id="cv-words" aria-hidden="true"><span class="cam-say" id="cv-drag">${icon("move", 14)}</span><span class="cam-say" id="cv-say"></span><span class="cam-caps" id="cv-caps"><span id="cv-arrows">${cap("&#8592;")}${cap("&#8593;")}${cap("&#8594;")}${cap("&#8595;")} move</span> <span>${cap("+")}${cap("&#8722;")} zoom</span></span></span>
        <span id="cv-hint" hidden></span>
        <span class="cam-coming" id="cv-coming" aria-hidden="true" hidden><span id="cv-lines"></span> <span id="cv-fps"></span></span>
        <span id="cv-coming-hint" hidden></span>
        <svg class="cam-map" id="cv-map" aria-hidden="true"><rect id="cv-all" rx="10"/><rect class="now" id="cv-now" rx="8"/></svg>
        <button type="button" class="bt" id="cv-middle">To the middle</button>
      </div>
      <div class="volume" id="cv-zoom" role="group" aria-label="Zoom">
        <button type="button" class="round small" id="cv-out" aria-label="Zoom out">${icon("minus", 18)}</button>
        <input type="range" class="vol" id="cv-slider" min="0" max="1000" step="1" aria-label="Zoom">
        <button type="button" class="round small" id="cv-in" aria-label="Zoom in">${icon("plus", 18)}</button>
        <span class="pct" id="cv-total"></span>
      </div>
      <p class="why" id="cv-empty" hidden></p>
      <div class="card" id="cv-card">
        <div class="cam-choices">
          <div id="cv-lens"><p>Lens</p><div class="cam-row">
            <div class="cam-pick" id="cv-sides" role="radiogroup" aria-label="Front or back"></div><i class="bar" id="cv-bar"></i>
            <div class="cam-pick" id="cv-lenses" role="radiogroup" aria-label="Lens"></div></div></div>
          <div><p>Quality</p><div class="cam-row"><div class="cam-pick" id="cv-sizes" role="radiogroup" aria-label="Quality"></div></div>
            <small id="cv-reopen" role="status"></small></div>
          <div id="cv-rate"><p>Frames per second</p><div class="cam-row"><div class="cam-pick" id="cv-rate-pick" role="radiogroup" aria-label="Frames per second"></div></div>
            <small id="cv-rate-limit" role="status"></small>${oldPart("cv-rate")}</div>
        </div>
        <div class="fr" id="cv-auto-row">
          <span><span id="l-cv-auto">Switch lens by itself</span><small id="cv-auto-about"></small></span>
          <div class="r"><button type="button" class="sw" role="switch" id="cv-auto" aria-labelledby="l-cv-auto" aria-describedby="cv-auto-about"></button></div>
        </div>
      </div>
      <p class="why cam-bad" id="cv-error" role="alert" hidden></p>`;
    const tray = $("tray");
    tray.after(section);

    const picture = $("cv-picture");
    const slider = $("cv-slider");
    const cam = desk(draw);
    const opened = () => !section.hidden;
    let updating = false; // the camera part has no answer yet

    /* how it stands */

    const SHORT = { on: "On", ready: "Ready", away: "Not at home" };
    const now = (d) => (cam.view.problem ? "Not working" : short(d));
    const light = (d) => (cam.view.problem ? "away" : d ? d.stands : "");
    const short = (d) => SHORT[d.stands] || (d.stands === "old" ? "Update Tether on the " : "Off on the ") + kind(d);

    // The line below the head of the phone controls: there while a device could be the camera.
    function drawLine() {
      const { view } = cam;
      const there = view && view.possible && view.on && view.devices.some((d) => d.stands === "ready" || d.stands === "on");
      line.hidden = !there;
      if (!there) return;
      const d = cam.chosen;
      const zoom = view.using && view.controls && view.controls.zoom;
      const more = view.problem ? "" : view.using && view.sees ? view.sees : zoom ? times(zoom.now) : "";
      dot($("cam-line-dot"), light(d));
      put($("cam-line-text"), !d ? "Choose a device" : now(d) + " \u00b7 %" + (more && " \u00b7 " + more),
        d ? d.name : "");
    }

    /* zoom and place: one command at a time, of those that wait only the newest, the last one always */

    const waiting = [];
    let sending = false;
    let last = -GAP;
    let want = null; // the zoom asked for, until the app has answered

    async function send(what, command, args) {
      const end = waiting.at(-1);
      if (!end || end.what !== what) waiting.push({ what, command, args: { device: cam.view.chosen, ...args } });
      // Each key is a way of its own, so they add up; a drag tells all of its way each time.
      else if (what === "key") Object.assign(end.args, { right: end.args.right + args.right, down: end.args.down + args.down });
      else Object.assign(end.args, args, end.args.begin ? { begin: true } : {});
      if (sending) return;
      sending = true;
      while (waiting.length) {
        const rest = last + GAP - performance.now();
        if (rest > 0) await new Promise((r) => setTimeout(r, rest));
        const next = waiting.shift();
        last = performance.now();
        await cam.ask(next.command, next.args);
        if (want !== null && !waiting.some((w) => w.what === "zoom")) {
          want = null;
          drawZoom();
        }
      }
      sending = false;
    }

    const zoom = () => (cam.view.controls && cam.view.controls.zoom) || null;
    const total = () => (want === null ? zoom().now : want);
    const canZoom = () => !!zoom() && zoom().least < zoom().most;

    // As much again for the same way on the slider, wherever it stands.
    const placeOf = (now) => Math.round((1000 * Math.log(now / zoom().least)) / Math.log(zoom().most / zoom().least));
    const totalAt = (place) => Math.round(zoom().least * (zoom().most / zoom().least) ** (place / 1000));

    function zoomTo(next) {
      const { least, most } = zoom();
      const now = Math.max(least, Math.min(most, next));
      if (now === total()) return;
      want = now;
      send("zoom", "camera_zoom", { total: now });
      drawZoom();
    }

    // Plus and minus: a fifth more or less, in steps that can be read.
    function step(up) {
      const now = total();
      const next = Math.round((up ? now * 1.2 : now / 1.2) / 10) * 10;
      zoomTo(up ? Math.max(next, now + 10) : Math.min(next, now - 10));
    }

    function drawZoom() {
      $("cv-zoom").hidden = !canZoom();
      if (!canZoom()) return;
      const now = total();
      // Left alone where it says the same: the thumb stays under the pointer.
      if (totalAt(Number(slider.value)) !== now) slider.value = placeOf(now);
      slider.style.setProperty("--fill", slider.value / 10 + "%");
      slider.setAttribute("aria-valuetext", times(now));
      put($("cv-total"), times(now));
      $("cv-out").setAttribute("aria-disabled", String(now <= zoom().least));
      $("cv-in").setAttribute("aria-disabled", String(now >= zoom().most));
    }

    /* the picture: its words, moving it, and which part is seen */

    const movable = () => {
      const c = cam.view.controls;
      return !!c && !!c.part && c.moves && !c.auto && (c.part.w < 1000 || c.part.h < 1000);
    };
    const inMiddle = ({ x, y, w, h }) => Math.abs(x + w / 2 - 500) <= 2 && Math.abs(y + h / 2 - 500) <= 2;
    let fading = 0;
    let said = "";

    function wake() {
      clearTimeout(fading);
      $("cv-words").classList.remove("faded");
      fading = setTimeout(() => $("cv-words").classList.add("faded"), FADE);
    }

    function drawWords() {
      const c = cam.view.controls;
      const can = movable();
      const keys = canZoom() && document.activeElement === picture && picture.matches(":focus-visible");
      const text = !canZoom() ? "" : can ? "Drag to move" : c.auto ? "Always the middle"
        : c.moves ? "Zoom in to move it" : "This " + kind(cam.chosen || {}) + " zooms only into the middle";
      $("cv-words").hidden = !text;
      $("cv-words").classList.toggle("keys", keys);
      $("cv-caps").hidden = !keys;
      $("cv-arrows").hidden = !can;
      $("cv-drag").hidden = !can || keys;
      $("cv-say").hidden = can && keys;
      put($("cv-say"), text);
      put($("cv-hint"), !text ? "" : can ? "The arrow keys move it, plus and minus zoom." : text + ". Plus and minus zoom.");
      if (text + keys !== said) {
        said = text + keys;
        wake();
      }
    }

    // The frame in the corner: all that the lens sees, and the part of it that is shown.
    function drawMap(part) {
      const [wide, high] = part.upright ? [180, 320] : [320, 180];
      const size = (rect, x, y, w, h) => Object.entries({ x, y, width: w, height: h }).forEach(([k, v]) => rect.setAttribute(k, v));
      $("cv-map").setAttribute("viewBox", `-4 -4 ${wide + 8} ${high + 8}`);
      $("cv-map").classList.toggle("upright", part.upright);
      size($("cv-all"), 0, 0, wide, high);
      size($("cv-now"), (part.x * wide) / 1000, (part.y * high) / 1000, (part.w * wide) / 1000, (part.h * high) / 1000);
    }

    function drawPicture() {
      const { view } = cam;
      picture.hidden = !view.using;
      if (!view.using) return;
      const can = movable();
      if (!can) drag = null;
      picture.classList.toggle("can", can);
      if (view.sees) drawRate(NO_RATE);
      picture.setAttribute("aria-label", "What the app on this PC gets" + (view.sees ? ": " + view.sees : ""));
      const middle = can && !inMiddle(view.controls.part);
      // The button goes once it is there: the keyboard stays with the picture.
      if (!middle && document.activeElement === $("cv-middle")) picture.focus({ preventScroll: true });
      $("cv-middle").hidden = !middle;
      $("cv-map").toggleAttribute("hidden", !can);
      if (can) drawMap(view.controls.part);
      drawWords();
    }

    let drags = 0;
    let drag = null; // where the pointer went down, and the way told last

    function dragTo(e) {
      if (!drag || e.pointerId !== drag.pointer) return;
      const box = $("cv-canvas").getBoundingClientRect();
      const part = (way, all) => Math.round((10000 * way) / all) / 10000;
      const right = part(e.clientX - drag.x, box.width);
      const down = part(e.clientY - drag.y, box.height);
      if (right === drag.right && down === drag.down) return;
      send("drag " + drag.number, "camera_move", { right, down, begin: !drag.told });
      Object.assign(drag, { right, down, told: true });
    }

    picture.addEventListener("pointerdown", (e) => {
      if (drag || e.button !== 0 || e.target.closest("button")) return;
      picture.focus({ preventScroll: true });
      if (!movable()) return;
      picture.setPointerCapture(e.pointerId);
      drag = { number: ++drags, pointer: e.pointerId, x: e.clientX, y: e.clientY, right: 0, down: 0, told: false };
      picture.classList.add("held");
    });
    picture.addEventListener("pointermove", dragTo);
    for (const end of ["pointerup", "pointercancel"]) {
      picture.addEventListener(end, (e) => {
        if (end === "pointerup") dragTo(e);
        if (drag && e.pointerId === drag.pointer) drag = null;
        if (!drag) picture.classList.remove("held");
      });
    }
    picture.addEventListener("pointerenter", wake);
    picture.addEventListener("focusin", drawWords);
    picture.addEventListener("focusout", () => setTimeout(() => {
      if (opened() && cam.view.using) drawWords();
    }));

    // Right shows what is further right, so the picture goes to the left.
    const WAYS = { ArrowLeft: [0.1, 0], ArrowRight: [-0.1, 0], ArrowUp: [0, 0.1], ArrowDown: [0, -0.1] };
    picture.addEventListener("keydown", (e) => {
      if (e.target !== picture || e.ctrlKey || e.altKey || e.metaKey) return;
      const way = WAYS[e.key];
      const plus = e.key === "+" || e.key === "=";
      if (way && movable()) send("key", "camera_move", { right: way[0], down: way[1], begin: true });
      else if ((plus || e.key === "-" || e.key === "_") && canZoom()) step(plus);
      else return;
      e.preventDefault();
      drawWords();
    });

    /* how many pictures a second the phone sends: it comes with each answer about the preview */

    let rated = -SECOND; // when it was written last

    function drawRate(rate, lines) {
      const box = $("cv-coming");
      const live = rate !== NO_RATE && !!feed && !cam.view.sees;
      if (!live && box.hidden) return;
      const time = performance.now();
      if (live && !box.hidden && time - rated < SECOND) return;
      const turned = live === box.hidden;
      rated = time;
      box.hidden = !live;
      const size = live && lines ? quality(lines) : "";
      put($("cv-lines"), size);
      put($("cv-fps"), live ? rate + " fps" : "");
      // Some screen readers say a description again when it changes under the keyboard.
      if (!turned && document.activeElement === picture) return;
      put($("cv-coming-hint"), live ? (size && size + ", ") + rate + " pictures a second." : "");
    }

    /* the preview: asked for only while it is seen and an app uses the camera */

    let feed = 0; // the number of the loop that asks, 0: none
    let feeds = 0;

    function clearPicture() {
      $("cv-canvas").getContext("2d").clearRect(0, 0, 640, 360);
    }

    function watch() {
      const wanted = opened() && !document.hidden && !!cam.view && cam.view.using;
      if (wanted === !!feed) return;
      feed = wanted ? ++feeds : 0;
      if (feed) return look(feed);
      clearPicture();
      drawRate(NO_RATE);
    }

    async function look(mine) {
      let after = 0;
      while (feed === mine) {
        const asked = performance.now();
        const fresh = await invoke("camera_picture", { after }).then(async (bytes) => {
          if (feed !== mine) return false;
          const head = bytes.byteLength < HEAD ? null : new DataView(bytes);
          drawRate(head ? head.getUint16(4, true) : NO_RATE, head && head.getUint16(6, true));
          if (bytes.byteLength <= HEAD) return false;
          after = head.getUint32(0, true);
          const image = await createImageBitmap(new Blob([new Uint8Array(bytes, HEAD)], { type: "image/jpeg" }));
          if (feed === mine) $("cv-canvas").getContext("2d").drawImage(image, 0, 0, 640, 360);
          image.close();
          return true;
        }).catch(() => false);
        if (feed !== mine) return;
        // Not more of them than the screen shows, and none while it shows nothing of this window.
        if (fresh) await new Promise((r) => requestAnimationFrame(r));
        // The app waits for a picture by itself. Without one it may answer at once.
        const rest = fresh ? 0 : REST - (performance.now() - asked);
        if (rest > 0) await new Promise((r) => setTimeout(r, rest));
      }
    }

    /* the devices to choose from */

    let listed = false;

    function drawDevices() {
      const { devices } = cam.view;
      const box = $("cv-devices");
      if (devices.length < 2) listed = false;
      $("cv-pick").hidden = devices.length < 2;
      $("cv-pick").setAttribute("aria-expanded", String(listed));
      box.hidden = !listed;
      const key = JSON.stringify([devices, cam.view.chosen]);
      if (!listed || key === box.dataset.key) return;
      box.dataset.key = key;
      const at = [...box.children].indexOf(document.activeElement);
      box.replaceChildren(...devices.map((d) => {
        const b = document.createElement("button");
        b.type = "button";
        const name = document.createElement("bdi");
        name.textContent = d.name;
        const small = document.createElement("small");
        small.textContent = short(d);
        b.append(name, small);
        b.setAttribute("aria-pressed", String(d.id === cam.view.chosen));
        b.addEventListener("click", () => {
          list(false);
          if (d.id !== cam.view.chosen) cam.ask("camera_choose", { id: d.id });
        });
        return b;
      }));
      if (at >= 0) box.children[Math.min(at, devices.length - 1)].focus();
    }

    function list(on) {
      const had = $("cv-devices").contains(document.activeElement);
      listed = on;
      draw();
      if (listed) ($("cv-devices").querySelector("[aria-pressed=true]") || $("cv-devices").firstChild).focus();
      else if (had) $("cv-pick").focus();
    }

    /* all of it */

    // The window is as tall as what is in it, as with the phone controls.
    let height = 0;
    function fit() {
      const end = [...section.children].filter((e) => e.offsetParent).at(-1).getBoundingClientRect().bottom;
      const next = Math.ceil(end + section.scrollTop + 15); // padding and border
      if (next === height) return;
      height = next;
      invoke("tray_fit", { height }).catch(() => {});
    }

    function draw() {
      if (!opened()) return;
      const { view } = cam;
      if (!view.possible || !view.on) return back();
      const d = cam.chosen;
      const c = view.controls;
      dot($("cv-dot"), light(d));
      put($("cv-state"), d ? now(d) + " \u00b7 %" : "Choose a device", d ? d.name : "");
      drawDevices();
      $("cv-problem").hidden = !view.problem;
      put($("cv-problem"), view.problem || "");
      if (!zoom()) want = null;
      drawPicture();
      drawZoom();
      $("cv-card").hidden = !c;
      $("cv-empty").hidden = !!c || !d;
      if (d) put($("cv-empty"), "% has not said yet what its camera can do.", d.name);
      $("cv-lens").hidden = !lensAndQuality(cam, $("cv-sides"), $("cv-bar"), $("cv-lenses"), $("cv-sizes"));
      put($("cv-reopen"), view.reopen ? SEES_LATER : "");
      rates(cam, "cv-rate", !updating && !view.busy);
      const auto = !!c && view.using && c.auto !== null;
      $("cv-auto-row").hidden = !auto;
      if (auto) {
        $("cv-auto").setAttribute("aria-checked", String(c.auto));
        put($("cv-auto-about"), c.auto ? "Moving is off: a new lens would make the picture jump."
          : "Zoom then changes the lens, as in your " + kind(d || {}) + "\u2019s camera.");
      }
      $("cv-error").hidden = !cam.error;
      put($("cv-error"), cam.error);
      fit();
      watch();
    }

    function open() {
      cam.error = "";
      listed = false;
      said = "";
      height = 0;
      tray.hidden = true;
      section.hidden = false;
      draw();
      // No control is picked out until the keyboard is used: Tab starts from here.
      section.focus({ preventScroll: true });
      section.scrollTop = 0;
    }

    function shut() {
      section.hidden = true;
      drag = null;
      picture.classList.remove("held");
      clearTimeout(fading);
      watch();
    }

    function back() {
      shut();
      tray.hidden = false;
      // tray.js asks anew: it has heard nothing meanwhile.
      document.dispatchEvent(new Event("tray-back"));
      $("cam-line").focus({ preventScroll: true });
    }

    $("cam-line").addEventListener("click", open);
    $("cv-back").addEventListener("click", back);
    $("cv-pick").addEventListener("click", () => list(!listed));
    $("cv-middle").addEventListener("click", () => cam.tell("camera_middle"));
    $("cv-rate-update").addEventListener("click", async () => {
      if (updating || cam.view.busy) return;
      updating = true;
      draw();
      await cam.ask("camera_update");
      updating = false;
      draw();
    });
    $("cv-auto").addEventListener("click", () => cam.tell("camera_auto", { on: !cam.view.controls.auto }));
    $("cv-out").addEventListener("click", () => step(false));
    $("cv-in").addEventListener("click", () => step(true));
    slider.addEventListener("input", () => zoomTo(totalAt(Number(slider.value))));
    slider.addEventListener("keydown", (e) => {
      const up = e.key === "ArrowRight" || e.key === "ArrowUp";
      if (!up && e.key !== "ArrowLeft" && e.key !== "ArrowDown") return;
      e.preventDefault();
      step(up);
    });
    document.addEventListener("keydown", (e) => {
      if (!opened() || e.key !== "Escape") return;
      e.preventDefault();
      if (listed) list(false);
      else back();
    });
    document.addEventListener("visibilitychange", () => {
      if (!opened()) return;
      watch();
      if (!document.hidden) cam.ask("camera_state");
    });
    // While the phone controls are in front, tray.js asks, and the line comes with its answer.
    listen("camera", () => {
      if (opened() && !document.hidden) cam.ask("camera_state");
    });
    for (const name of ["tray-show", "popup-open", "popup-show"]) listen(name, shut);

    window.trayCamera = (view) => {
      cam.take(view || null);
      drawLine();
    };
  }

  if ($("cam")) settings($("cam"));
  if ($("t-cam")) popup($("t-cam"));
})();
