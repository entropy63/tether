"use strict";
// A phone or tablet as the PC's webcam: the page "Camera" in Settings, and the line and the view in the
// popup near the clock. The app decides everything; this shows its answer and sends the
// person's choices back (docs/camera-page.md). Names are set as text, never as HTML.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);

  const { icon, kind, put, quality, times } = window.cameraPicture;

  /* ---------- for both pages ---------- */

  const DOTS = { on: "ok", ready: "ok", away: "warn", recording: "rec" };
  const SEES_LATER = "The app sees it after you open the camera again.";
  const OLD_PART = "60 needs a small update of the camera part. Windows asks once.";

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
      failed: "", // the command that the error is of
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
          if (!quiet) Object.assign(me, { error: String(e), failed: command });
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
  // `fixed`: it cannot be changed now.
  function choices(box, all, now, press, fixed = false) {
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
    box.classList.toggle("fixed", fixed);
    for (const { firstChild } of box.children) {
      firstChild.checked = firstChild.value === String(now);
      firstChild.disabled = fixed;
    }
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
      }, !!cam.view.record);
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
    }, !!view.record);
    put($(id + "-limit"), view.record ? "Quality and rate are fixed while you record."
      : c.rate_most ? c.rate + " works up to " + quality(c.rate_most) + "." : "");
    $(id + "-old").hidden = !view.update || !!view.record;
    $(id + "-update").setAttribute("aria-disabled", String(!free));
  }

  // Below the quality. A device that tells no rates has no row below for it.
  function aboutQuality({ view }) {
    if (view.record && !(view.controls && view.controls.rates.length > 1)) return "Quality is fixed while you record.";
    return view.reopen ? SEES_LATER : "";
  }
  const oldPart = (id) => `<div class="cam-old" id="${id}-old" hidden><small id="${id}-why">${OLD_PART}</small>` +
    `<button type="button" class="bt" id="${id}-update" aria-describedby="${id}-why">Update</button></div>`;

  /* ---------- how it stands ---------- */

  const SHORT = { on: "On", ready: "Ready", away: "Not at home" };
  const short = (d) => SHORT[d.stands] || (d.stands === "old" ? "Update Tether on the " : "Off on the ") + kind(d);

  // In a word or two, and for the dot. A problem is one of the PC's apps: by hand it works all the same.
  function standing({ view, chosen }) {
    if (view.record) return ["Recording", "recording"];
    if (view.problem && !view.hand) return ["Not working", "away"];
    if (!chosen) return ["", ""];
    if (view.hand && chosen.stands === "ready" && !view.cannot.record) return ["Connecting", "ready"];
    // No video, and it is not for Tether to end that.
    if (view.hand && view.sees && view.cannot.record && chosen.stands !== "away") return ["Waiting", "away"];
    return [short(chosen), chosen.stands];
  }

  /* ---------- by hand: on and off, a photo, a recording ---------- */

  const FOLDERS = { photos: "Pictures\\Tether", videos: "Videos\\Tether" }; // as long as the chosen one is not there
  // Why a recording has no sound although one was chosen. While it waits, nothing is recorded at all.
  const silent = ({ record, keep, cannot }) => (record && record.sound === false && !record.waits && keep.sound && keep.sound !== "none"
    ? cannot.sound || "No sound is recorded now." : "");
  const isGone = (keep, which) => (keep.gone || []).includes(which);
  const folder = ({ keep }, kind) => {
    const which = kind === "photo" ? "photos" : "videos";
    return isGone(keep, which) ? FOLDERS[which] : keep[which];
  };

  // How long it records: 03:12, or 1:03:12.
  function lasted(since) {
    const all = Math.max(0, Math.floor((Date.now() - since) / 1000));
    const two = (n) => String(n).padStart(2, "0");
    const hours = Math.floor(all / 3600);
    return (hours ? hours + ":" : "") + two(Math.floor(all / 60) % 60) + ":" + two(all % 60);
  }

  // Writes that time on each full second, while `since` is given.
  function clock(write) {
    let timer = 0;
    return (since) => {
      clearTimeout(timer);
      if (since === null) return;
      const tick = () => {
        write(lasted(since));
        timer = setTimeout(tick, 1000 - (Math.max(0, Date.now() - since) % 1000) + 5);
      };
      tick();
    };
  }

  // The time is seen only: said each second, it would be in the way of everything else. It is in the
  // description, which stands still while the keyboard is there.
  function hint(node, button, time) {
    if (document.activeElement !== button || !node.textContent) put(node, time && "It has recorded for " + time + ".");
  }

  const actsHtml = (id) => `
    <button type="button" class="cam-act" id="${id}-photo" aria-describedby="${id}-about">${icon("cam", 18)}Photo</button>
    <button type="button" class="cam-act" id="${id}-record" aria-describedby="${id}-record-hint ${id}-silent ${id}-about"><i></i><span id="${id}-record-word"></span><time id="${id}-time"></time><span class="cam-mute" id="${id}-mute" hidden>${icon("mute", 15)}</span><span class="cam-tip" id="${id}-silent"></span></button>
    <button type="button" class="cam-act" id="${id}-turn-off" aria-describedby="${id}-about">${icon("power", 18)}Turn off</button>
    <span id="${id}-record-hint" hidden></span>`;
  const saidHtml = (id) => `
    <p class="cam-about" id="${id}-about" role="status" hidden></p>
    <p class="cam-about cam-bad" id="${id}-no" role="alert" hidden></p>`;
  const savedHtml = (id, button) => `
    <div class="cam-saved" id="${id}-saved" hidden><img id="${id}-thumb" alt="" hidden>
      <span role="status"><span id="${id}-saved-title"></span><small id="${id}-saved-folder"></small></span>
      <button type="button" class="${button}" id="${id}-show">Show in folder</button></div>`;
  const BY_HAND = ["camera_hand", "camera_photo", "camera_record", "camera_show"];

  // What those do, in both places. `seen`: whether this is before the person. `brief`: what was saved is
  // told for a moment only, and only if it came while they look.
  function byHand({ id, cam, seen, draw, brief }) {
    const at = (part) => $(id + "-" + part);
    const MOMENT = 8000;
    const going = new Set(); // commands without an answer yet
    let known = null; // what was saved and is no news
    let timer = 0;
    const tick = clock((time) => {
      put(at("time"), time);
      at("time").classList.toggle("long", time.length > 5);
      hint(at("record-hint"), at("record"), time);
    });

    async function run(command, args) {
      if (going.has(command)) return;
      going.add(command);
      draw();
      await cam.ask(command, args);
      going.delete(command);
      draw();
    }

    // Why something cannot be done, or what is good to know before it is.
    function about({ hand, app, record, cannot }) {
      // Before its first picture there is nothing to wait for, and nothing saved.
      if (record && record.waits && record.parts) return "The recording waits for the phone, for a minute at most. All until now is saved.";
      const why = [...new Set([cannot.photo, record ? null : cannot.record])].filter(Boolean).join(" ");
      return why || (hand && app ? "An app on this PC uses it too. Turn off leaves it on for the app." : "");
    }

    function end() {
      // Not under the pointer or the keyboard.
      if (at("saved").matches(":hover, :focus-within")) timer = setTimeout(end, 1500);
      else {
        at("saved").hidden = true;
        draw();
      }
    }

    function drawSaved({ saved, note, keep }) {
      if (brief && saved && saved.id !== known && !note) {
        clearTimeout(timer);
        timer = setTimeout(end, MOMENT);
        at("saved").hidden = false;
      }
      // A note tells of it already, with the same button.
      if (!saved || note) at("saved").hidden = true;
      else if (!brief) at("saved").hidden = false;
      known = saved && saved.id;
      if (!saved) return;
      put(at("saved-title"), saved.kind === "photo" ? "Photo saved" : "Recording saved");
      put(at("saved-folder"), "%", folder({ keep }, saved.kind));
      at("thumb").hidden = !saved.thumb;
      if (saved.thumb && at("thumb").src !== saved.thumb) at("thumb").src = saved.thumb;
    }

    at("photo").addEventListener("click", () => {
      if (at("photo").getAttribute("aria-disabled") !== "true") run("camera_photo", {});
    });
    at("record").addEventListener("click", () => {
      if (at("record").getAttribute("aria-disabled") !== "true") run("camera_record", { on: !cam.view.record });
    });
    at("turn-on").addEventListener("click", () => {
      if (at("turn-on").getAttribute("aria-disabled") !== "true") run("camera_hand", { on: true });
    });
    at("turn-off").addEventListener("click", () => run("camera_hand", { on: false }));
    at("show").addEventListener("click", () => run("camera_show", { id: cam.view.saved.id }));

    return {
      draw() {
        const { view } = cam;
        const { record, cannot, using, hand } = view;
        const d = cam.chosen;
        const held = document.activeElement;
        const off = (part, yes) => at(part).setAttribute("aria-disabled", String(!!yes));
        at("picture").classList.toggle("records", !!record);
        at("turn-on").hidden = using;
        off("turn-on", !d || !["on", "ready"].includes(d.stands) || going.has("camera_hand"));
        for (const part of ["photo", "record"]) at(part).hidden = !using;
        // An app alone has it: that is not for us to turn off.
        at("turn-off").hidden = !using || !hand;
        off("turn-off", going.has("camera_hand"));
        off("photo", cannot.photo || (record && record.waits) || going.has("camera_photo"));
        off("record", (!record && cannot.record) || going.has("camera_record"));
        at("record").classList.toggle("records", !!record);
        put(at("record-word"), record ? "Stop" : "Record");
        at("record").setAttribute("aria-label", record ? "Stop recording" : "Record");
        at("time").hidden = !record;
        if (!record) put(at("record-hint"), "");
        const mute = silent(view);
        at("mute").hidden = !mute;
        at("record").classList.toggle("muted", !!mute);
        put(at("silent"), mute);
        tick(record && seen() && !document.hidden ? record.since : null);
        const said = using ? about(view) : "";
        // In the popup there is no room for both a note and what is only good to know: then it is at the buttons.
        at("about").hidden = !said || (brief && !!view.note && !cannot.photo && !cannot.record);
        put(at("about"), said);
        const no = BY_HAND.includes(cam.failed) ? cam.error : "";
        at("no").hidden = !no;
        put(at("no"), no);
        drawSaved(view);
        // What had the keyboard is gone.
        if (["turn-on", "turn-off", "photo", "record"].some((part) => at(part) === held) && !held.offsetParent) {
          (at(using ? "picture" : "turn-on")).focus({ preventScroll: true });
        }
      },
      // The person comes: what was saved before is no news.
      open() {
        known = cam.view.saved && cam.view.saved.id;
        clearTimeout(timer);
        at("saved").hidden = true;
      },
      shut() {
        clearTimeout(timer);
        tick(null);
      },
    };
  }
  // An error of those stands beside them, the others where they always were.
  const otherError = (cam) => (BY_HAND.includes(cam.failed) ? "" : cam.error);

  /* ---------- Settings, Camera ---------- */

  function settings(root) {
    const WARNING = "Windows will ask. Other cameras of this PC may stop for a moment.";
    const folderRow = (which, name) => `
        <div class="fr folds"><span class="grow">${name}<small class="path" id="cam-${which}"></small><small class="err-text" id="cam-${which}-gone" role="status"></small></span>
          <div class="r"><button type="button" class="bt" id="cam-${which}-open" aria-label="Open the folder for ${name.toLowerCase()}">Open</button><button type="button" class="bt" id="cam-${which}-pick" aria-label="Change the folder for ${name.toLowerCase()}">Change</button></div></div>`;
    root.innerHTML = `
      <p class="banner-note" id="cam-problem" role="status" hidden></p>
      <p class="banner-note" id="cam-told" hidden><span id="cam-told-text" role="status"></span> <button type="button" class="link" id="cam-told-show">Show in folder</button></p>
      <div class="cam-stage" id="cam-stage">
        <div class="cam-seen">
          <div class="cam-blank" id="cp-blank">${icon("cam", 34)}<span id="cp-blank-text"></span></div>
          ${window.cameraPicture.pictureHtml("cp")}${window.cameraPicture.zoomHtml("cp")}
        </div>
        <div class="cam-side">
          <div class="cam-how" role="status"><span class="st"><span class="dot" id="cp-dot"></span><span id="cp-state"></span></span><small id="cp-name"></small></div>
          <button type="button" class="cam-act first" id="cp-turn-on" aria-describedby="cp-state">${icon("power", 18)}Turn on camera</button>${actsHtml("cp")}${saidHtml("cp")}${savedHtml("cp", "link")}
        </div>
      </div>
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
      <div id="cam-keep" hidden>
        <h2>Photos and recordings</h2>
        <div class="set">${folderRow("photos", "Photos")}${folderRow("videos", "Recordings")}
          <div class="fr cam-quality" id="cam-sound-row" hidden>
            <span id="l-cam-sound">Sound of recordings<small>A microphone is on only while you record.</small></span>
            <div class="cam-pick" id="cam-sound" role="radiogroup" aria-labelledby="l-cam-sound" aria-describedby="cam-sound-mic cam-sound-about"></div>
            <small class="say" id="cam-sound-mic" role="status" hidden></small>
            <small class="say" id="cam-sound-about" role="status"></small>
          </div>
          <div class="fr cam-quality">
            <span id="l-cam-turned">When the phone is turned while recording<small id="cam-turned-about">New files are each the right way up. In one file, what comes after the turn lies on its side.</small></span>
            <div class="cam-pick" id="cam-turned" role="radiogroup" aria-labelledby="l-cam-turned"></div>
          </div>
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
    const seen = () => onPage && !!cam.view && cam.view.possible && cam.view.on;
    const picture = window.cameraPicture.bind({ id: "cp", cam, shown: seen });
    const hand = byHand({ id: "cp", cam, seen, draw, brief: false });

    const locked = () => working || !!cam.view.busy;
    const flip = () => cam.tell("camera_side", { front: !cam.view.controls.front });
    const canFlip = (d) => cam.view.using && d.stands === "on" && d.id === cam.view.chosen
      && !!cam.view.controls && cam.view.controls.sides.length > 1;

    // Who uses the camera, or what stands in place of its picture. "%": the name.
    function use(byApp) {
      const { view } = cam;
      if (view.record) return "Recording to this PC.";
      if (view.sees) return view.app ? "The app shows: " + view.sees : view.sees;
      if (!view.hand) return byApp;
      return view.app ? "Turned on by you, and an app on this PC uses it too." : "Turned on by you.";
    }

    function stands(d) {
      const { view } = cam;
      const kept = d.id === view.chosen && view.controls;
      // An app waits for it, and may go on waiting: for a tap on the phone, say.
      const ready = d.id === view.chosen && view.sees ? ". " + use("") : "";
      return {
        on: "On. " + use("An app on this PC is using its camera."),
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
        line.querySelector("input").disabled = !!cam.view.record;
        dot(line.querySelector(".dot"), d.stands);
        put(line.querySelector(".how"), stands(d));
        line.querySelector(".r").hidden = !canFlip(d);
      });
    }

    // With one device there is nothing to choose: how it stands, and what to do.
    function one(d) {
      const about = !d ? ["No phone or tablet is paired", "Pair one under Phones, then turn on PC camera in Tether on it, in Settings."] : {
        on: ["On", use("An app on this PC is using the camera of %.")],
        ready: ["Ready", cam.view.sees ? use("") : "% turns on when an app opens \u201cTether phone camera\u201d."],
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

    // The picture, and what is done with it by hand.
    function stage() {
      const { view, chosen } = cam;
      const there = view.on && !!chosen;
      $("cam-stage").hidden = !there;
      if (!there) return;
      const [state, light] = standing(cam);
      dot($("cp-dot"), light);
      put($("cp-state"), state);
      put($("cp-name"), "%", chosen.name);
      $("cp-blank").hidden = view.using;
      put($("cp-blank-text"), "The picture of % is shown here.", chosen.name);
      picture.draw();
      hand.draw();
    }

    function keeping() {
      const { view } = cam;
      $("cam-keep").hidden = !view.on;
      if (!view.on) return;
      for (const [which, what] of [["photos", "Photos"], ["videos", "Recordings"]]) {
        const gone = isGone(view.keep, which);
        put($("cam-" + which), "%", view.keep[which]);
        put($("cam-" + which + "-gone"), gone ? "This folder is not there. " + what + " go to " + FOLDERS[which] + " until it is back." : "");
      }
      // An app from before says nothing of it.
      const { sound } = view.keep;
      $("cam-sound-row").hidden = !sound;
      if (sound) {
        choices($("cam-sound"), [["phone", "Phone's microphone"], ["pc", "PC's microphone"], ["none", "No sound"]], sound, (source, same) => {
          if (!same) cam.ask("camera_keep", { sound: source });
        }, !!view.record);
        // Which one that is, Windows decides. An app from before says nothing of it.
        const { mic } = view.keep;
        const told = sound !== "pc" || mic === undefined ? "" : mic ? "Now: %, as chosen in Windows."
          : view.cannot.sound ? "" : "Windows has no microphone.";
        $("cam-sound-mic").hidden = !told;
        put($("cam-sound-mic"), told, mic || "");
        put($("cam-sound-about"), [view.record && "Sound is fixed while you record.", view.cannot.sound].filter(Boolean).join(" "));
      }
      choices($("cam-turned"), [["new", "Start a new file"], ["same", "Keep one file"]], view.keep.turned, (turned, same) => {
        if (!same) cam.ask("camera_keep", { turned });
      });
    }

    function line(id, text) {
      $(id).hidden = !text;
      put($(id), text || "");
    }

    function draw() {
      const { view } = cam;
      const held = root.contains(document.activeElement) ? document.activeElement : null;
      root.hidden = $("nav-camera").hidden = $("ph-cam").hidden = !view.possible;
      if (!view.possible) {
        if (onPage) $("nav-phones").click();
        return;
      }
      if (!onPage) return;
      stage();
      keeping();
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
      put($("cam-reopen"), aboutQuality(cam));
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
      // With the switch on it is about a recording that ended by itself.
      line("cam-note", view.on ? "" : view.note);
      $("cam-told").hidden = !view.on || !view.note;
      put($("cam-told-text"), view.on && view.note ? view.note : "");
      $("cam-told-show").hidden = !view.saved || view.saved.kind !== "video";
      line("cam-error", otherError(cam));
      picture.watch();
      // What had the keyboard is gone, and nothing has taken it over.
      if (held && [held, document.body].includes(document.activeElement) && (!held.isConnected || !held.offsetParent || held.disabled)) $("cam-on").focus();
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

    for (const which of ["photos", "videos"]) {
      $("cam-" + which + "-open").addEventListener("click", () => cam.ask("camera_folder", { which }));
      $("cam-" + which + "-pick").addEventListener("click", () => cam.ask("camera_folder_pick", { which }));
    }
    $("cam-told-show").addEventListener("click", () => cam.ask("camera_show", { id: cam.view.saved.id }));
    $("ph-cam-open").addEventListener("click", () => $("nav-camera").click());

    const refresh = () => {
      if (onPage && !document.hidden) cam.ask("camera_state");
    };
    document.querySelectorAll(".side button").forEach((b) => b.addEventListener("click", () => {
      const was = onPage;
      onPage = b.id === "nav-camera";
      asking = null;
      cam.error = "";
      if (onPage && !was) picture.open();
      if (!onPage && was) {
        hand.shut();
        picture.shut();
      }
      refresh();
    }));
    document.addEventListener("visibilitychange", () => {
      if (document.hidden && onPage) {
        hand.shut();
        picture.watch();
      } else refresh();
    });
    listen("camera", refresh);
    // Once, for the menu: a PC that cannot has no such page.
    cam.ask("camera_state");
  }

  /* ---------- The popup: a line, and a view of its own ---------- */

  function popup(line) {
    line.innerHTML = `
      <button type="button" class="cam-line" id="cam-line" aria-describedby="cam-line-hint"><span class="cam-badge">${icon("cam", 18)}</span><span class="cam-text">Camera <small class="st"><span class="dot" id="cam-line-dot"></span><span id="cam-line-text"></span><time id="cam-line-time" aria-hidden="true"></time></small></span>${icon("right", 18)}</button>
      <button type="button" class="cam-act records" id="cam-line-stop" aria-label="Stop recording" hidden><i></i>Stop</button><span id="cam-line-hint" hidden></span>`;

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
      <p class="banner" id="cv-told" hidden><span id="cv-told-text" role="status"></span> <button type="button" class="link" id="cv-told-show">Show in folder</button></p>
      <div class="cam-over" id="cv-over">
        <div class="cam-blank" id="cv-blank">${icon("cam", 30)}<button type="button" class="bt pri" id="cv-turn-on" aria-describedby="cv-state">Turn on camera</button></div>${window.cameraPicture.pictureHtml("cv")}${savedHtml("cv", "bt")}
      </div>
      <div class="cam-acts" id="cv-acts" role="group" aria-label="Camera">${actsHtml("cv")}</div>${saidHtml("cv")}${window.cameraPicture.zoomHtml("cv")}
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

    const cam = desk(draw);
    const opened = () => !section.hidden;
    let updating = false; // the camera part has no answer yet
    const picture = window.cameraPicture.bind({ id: "cv", cam, shown: opened });
    const hand = byHand({ id: "cv", cam, seen: opened, draw, brief: true });
    let ended = 0; // for a moment after Stop on the line
    const tick = clock((time) => {
      put($("cam-line-time"), time);
      hint($("cam-line-hint"), $("cam-line"), time);
    });

    // The line below the head of the phone controls: there while a device could be the camera.
    function drawLine() {
      const { view } = cam;
      const there = view && view.possible && view.on
        && (view.using || !!view.record || view.devices.some((d) => d.stands === "ready" || d.stands === "on"));
      line.hidden = !there;
      const { record } = there ? view : { record: null };
      tick(record && !opened() && !document.hidden ? record.since : null);
      if (!there) return;
      const d = cam.chosen;
      const [state, light] = standing(cam);
      const held = document.activeElement === $("cam-line-stop");
      line.classList.toggle("records", !!record);
      $("cam-line-time").hidden = $("cam-line-stop").hidden = !record;
      if (held && !record) $("cam-line").focus();
      dot($("cam-line-dot"), light);
      if (cam.error || record || ended) return put($("cam-line-text"), cam.error || (record ? state : "Recording saved"));
      put($("cam-line-hint"), "");
      const zoom = view.using && view.controls && view.controls.zoom;
      const more = view.problem ? "" : view.using && view.sees ? view.sees : zoom ? times(zoom.now) : "";
      put($("cam-line-text"), !d ? "Choose a device" : state + " \u00b7 %" + (more && " \u00b7 " + more),
        d ? d.name : "");
    }

    /* the devices to choose from */

    let listed = false;

    function drawDevices() {
      const { devices } = cam.view;
      const box = $("cv-devices");
      const some = devices.length > 1 && !cam.view.record;
      if (!some) listed = false;
      $("cv-pick").hidden = !some;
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
      if (!opened()) return drawLine();
      const { view } = cam;
      if (!view.possible || !view.on) return back();
      const d = cam.chosen;
      const c = view.controls;
      const [state, light] = standing(cam);
      dot($("cv-dot"), light);
      put($("cv-state"), d ? state + " \u00b7 %" : "Choose a device", d ? d.name : "");
      drawDevices();
      $("cv-problem").hidden = !view.problem;
      put($("cv-problem"), view.problem || "");
      $("cv-told").hidden = !view.note;
      put($("cv-told-text"), view.note || "");
      $("cv-told-show").hidden = !view.saved || view.saved.kind !== "video";
      $("cv-over").hidden = !view.using && !d;
      $("cv-blank").hidden = view.using;
      $("cv-acts").hidden = !view.using;
      $("cv-acts").classList.toggle("two", !view.hand);
      picture.draw();
      hand.draw();
      // With a sentence or a note there is less room: then the switch below is without its explanation.
      section.classList.toggle("tight", !$("cv-about").hidden || !!view.note);
      $("cv-card").hidden = !c;
      $("cv-empty").hidden = !!c || !d;
      if (d) put($("cv-empty"), "% has not said yet what its camera can do.", d.name);
      $("cv-lens").hidden = !lensAndQuality(cam, $("cv-sides"), $("cv-bar"), $("cv-lenses"), $("cv-sizes"));
      put($("cv-reopen"), aboutQuality(cam));
      rates(cam, "cv-rate", !updating && !view.busy);
      const auto = !!c && view.using && c.auto !== null;
      $("cv-auto-row").hidden = !auto;
      if (auto) {
        $("cv-auto").setAttribute("aria-checked", String(c.auto));
        put($("cv-auto-about"), c.auto ? "Moving is off: a new lens would make the picture jump."
          : "Zoom then changes the lens, as in your " + kind(d || {}) + "\u2019s camera.");
      }
      $("cv-error").hidden = !otherError(cam);
      put($("cv-error"), otherError(cam));
      fit();
      picture.watch();
    }

    function open() {
      cam.error = "";
      listed = false;
      picture.open();
      hand.open();
      tick(null);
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
      hand.shut();
      tick(null);
      picture.shut();
    }

    function back() {
      shut();
      cam.error = "";
      tray.hidden = false;
      // tray.js asks anew: it has heard nothing meanwhile.
      document.dispatchEvent(new Event("tray-back"));
      $("cam-line").focus({ preventScroll: true });
    }

    $("cam-line").addEventListener("click", open);
    $("cam-line-stop").addEventListener("click", async () => {
      await cam.ask("camera_record", { on: false });
      if (cam.error) return;
      clearTimeout(ended);
      ended = setTimeout(() => {
        ended = 0;
        if (cam.view) drawLine();
      }, 4000);
      drawLine();
    });
    $("cv-told-show").addEventListener("click", () => cam.ask("camera_show", { id: cam.view.saved.id }));
    $("cv-back").addEventListener("click", back);
    $("cv-pick").addEventListener("click", () => list(!listed));
    $("cv-rate-update").addEventListener("click", async () => {
      if (updating || cam.view.busy) return;
      updating = true;
      draw();
      await cam.ask("camera_update");
      updating = false;
      draw();
    });
    $("cv-auto").addEventListener("click", () => cam.tell("camera_auto", { on: !cam.view.controls.auto }));
    document.addEventListener("keydown", (e) => {
      if (!opened() || e.key !== "Escape") return;
      e.preventDefault();
      if (listed) list(false);
      else back();
    });
    document.addEventListener("visibilitychange", () => {
      if (!opened()) return;
      picture.watch();
      if (document.hidden) hand.shut();
      else cam.ask("camera_state");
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
