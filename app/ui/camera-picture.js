"use strict";
// The picture of the camera, with its zoom, and dragging it: for the popup near the clock and for the page in
// Settings (camera.js). Which ids it has, the caller says: two of them in one page would be two cameras.
window.cameraPicture = (() => {
  const { invoke } = window.__TAURI__.core;
  const $ = (id) => document.getElementById(id);

  const quality = (lines) => (lines === 2160 ? "4K" : lines + "p");
  const times = (hundredths) => Math.round(hundredths / 10) / 10 + "x";
  const kind = (device) => (device.tablet ? "tablet" : "phone");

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

  const GAP = 50; // the phone hears of a zoom or a place at most 20 times a second
  const FADE = 4000; // how long the words stay on the picture
  const REST = 500; // after an answer without a picture
  const HEAD = 8; // in front of each picture: its number, then the rate and the lines of the video
  const NO_RATE = 0xffff;
  const SECOND = 950; // the rate is written so often; a little less, as an answer without a picture takes a second
  // Also those of camera.js. Each is drawn where it is used: the two pages share no sheet of them.
  const ICONS = {
    cam: '<rect x="3" y="7" width="18" height="12.5" rx="2.5"/><path d="M8.5 7l1.3-2.5h4.4L15.5 7"/><circle cx="12" cy="13.2" r="3.2"/>',
    move: '<path d="M12 4v16M4 12h16M9.5 6.5L12 4l2.5 2.5M9.5 17.5L12 20l2.5-2.5M6.5 9.5L4 12l2.5 2.5M17.5 9.5L20 12l-2.5 2.5"/>',
    right: '<path d="M9.5 6l6 6-6 6"/>',
    back: '<path d="M14.5 6l-6 6 6 6"/>',
    down: '<path d="M6 9.5l6 6 6-6"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    mute: '<path d="M9 9.5V11a3 3 0 0 0 4.6 2.5M15 11V6.5a3 3 0 0 0-5.7-1.3"/><path d="M5.5 11a6.5 6.5 0 0 0 10.6 5M18.5 11a6.5 6.5 0 0 1-.5 2.5M12 17.5V21M4 3.5l16 17"/>',
    power: '<path d="M12 3.5v8"/><path d="M7.2 6.8a7.5 7.5 0 1 0 9.6 0"/>',
  };
  const icon = (name, size) => `<svg viewBox="0 0 24 24" width="${size}" height="${size}" aria-hidden="true">${ICONS[name]}</svg>`;
  const cap = (key) => `<span class="key">${key}</span>`;

  const pictureHtml = (id) => `
      <div class="cam-picture" id="${id}-picture" role="application" tabindex="0" aria-describedby="${id}-hint ${id}-coming-hint">
        <canvas id="${id}-canvas" width="640" height="360" aria-hidden="true"></canvas>
        <span class="cam-words" id="${id}-words" aria-hidden="true"><span class="cam-say" id="${id}-drag">${icon("move", 14)}</span><span class="cam-say" id="${id}-say"></span><span class="cam-caps" id="${id}-caps"><span id="${id}-arrows">${cap("&#8592;")}${cap("&#8593;")}${cap("&#8594;")}${cap("&#8595;")} move</span> <span>${cap("+")}${cap("&#8722;")} zoom</span></span></span>
        <span id="${id}-hint" hidden></span>
        <span class="cam-coming" id="${id}-coming" aria-hidden="true" hidden><span id="${id}-lines"></span> <span id="${id}-fps"></span></span>
        <span id="${id}-coming-hint" hidden></span>
        <svg class="cam-map" id="${id}-map" aria-hidden="true"><rect id="${id}-all" rx="10"/><rect class="now" id="${id}-now" rx="8"/></svg>
        <button type="button" class="bt" id="${id}-middle">To the middle</button>
      </div>`;
  const zoomHtml = (id) => `
      <div class="volume" id="${id}-zoom" role="group" aria-label="Zoom">
        <button type="button" class="round small" id="${id}-out" aria-label="Zoom out">${icon("minus", 18)}</button>
        <input type="range" class="vol" id="${id}-slider" min="0" max="1000" step="1" aria-label="Zoom">
        <button type="button" class="round small" id="${id}-in" aria-label="Zoom in">${icon("plus", 18)}</button>
        <span class="pct" id="${id}-total"></span>
      </div>`;

  // `cam`: the camera view and its commands. `shown`: whether the person has this picture before them.
  function bind({ id, cam, shown }) {
    const at = (part) => $(id + "-" + part);
    const picture = at("picture");
    const slider = at("slider");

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
    // Turned on by hand, and no video is to be had: nothing to zoom or move, only the words.
    const blind = () => cam.view.hand && !!cam.view.sees && !!cam.view.cannot.photo;
    const canZoom = () => !!zoom() && zoom().least < zoom().most && !blind();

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
      at("zoom").hidden = !canZoom();
      if (!canZoom()) return;
      const now = total();
      // Left alone where it says the same: the thumb stays under the pointer.
      if (totalAt(Number(slider.value)) !== now) slider.value = placeOf(now);
      slider.style.setProperty("--fill", slider.value / 10 + "%");
      slider.setAttribute("aria-valuetext", times(now));
      put(at("total"), times(now));
      at("out").setAttribute("aria-disabled", String(now <= zoom().least));
      at("in").setAttribute("aria-disabled", String(now >= zoom().most));
    }

    /* the picture: its words, moving it, and which part is seen */

    const movable = () => {
      const c = cam.view.controls;
      return !!c && !!c.part && !blind() && c.moves && !c.auto && (c.part.w < 1000 || c.part.h < 1000);
    };
    const inMiddle = ({ x, y, w, h }) => Math.abs(x + w / 2 - 500) <= 2 && Math.abs(y + h / 2 - 500) <= 2;
    let fading = 0;
    let said = "";

    function wake() {
      clearTimeout(fading);
      at("words").classList.remove("faded");
      fading = setTimeout(() => at("words").classList.add("faded"), FADE);
    }

    function drawWords() {
      const c = cam.view.controls;
      const can = movable();
      const keys = canZoom() && document.activeElement === picture && picture.matches(":focus-visible");
      const text = !canZoom() ? "" : can ? "Drag to move" : c.auto ? "Always the middle"
        : c.moves ? "Zoom in to move it" : "This " + kind(cam.chosen || {}) + " zooms only into the middle";
      at("words").hidden = !text;
      at("words").classList.toggle("keys", keys);
      at("caps").hidden = !keys;
      at("arrows").hidden = !can;
      at("drag").hidden = !can || keys;
      at("say").hidden = can && keys;
      put(at("say"), text);
      put(at("hint"), !text ? "" : can ? "The arrow keys move it, plus and minus zoom." : text + ". Plus and minus zoom.");
      if (text + keys !== said) {
        said = text + keys;
        wake();
      }
    }

    // The frame in the corner: all that the lens sees, and the part of it that is shown.
    function drawMap(part) {
      const [wide, high] = part.upright ? [180, 320] : [320, 180];
      const size = (rect, x, y, w, h) => Object.entries({ x, y, width: w, height: h }).forEach(([k, v]) => rect.setAttribute(k, v));
      at("map").setAttribute("viewBox", `-4 -4 ${wide + 8} ${high + 8}`);
      at("map").classList.toggle("upright", part.upright);
      size(at("all"), 0, 0, wide, high);
      size(at("now"), (part.x * wide) / 1000, (part.y * high) / 1000, (part.w * wide) / 1000, (part.h * high) / 1000);
    }

    function drawPicture() {
      const { view } = cam;
      picture.hidden = !view.using;
      if (!view.using) return;
      const can = movable();
      if (!can) drag = null;
      picture.classList.toggle("can", can);
      if (view.sees) drawRate(NO_RATE);
      picture.setAttribute("aria-label", (view.app ? "What the app on this PC gets" : "The camera's picture") + (view.sees ? ": " + view.sees : ""));
      const middle = can && !inMiddle(view.controls.part);
      // The button goes once it is there: the keyboard stays with the picture.
      if (!middle && document.activeElement === at("middle")) picture.focus({ preventScroll: true });
      at("middle").hidden = !middle;
      at("map").toggleAttribute("hidden", !can);
      if (can) drawMap(view.controls.part);
      drawWords();
    }

    let drags = 0;
    let drag = null; // where the pointer went down, and the way told last

    function dragTo(e) {
      if (!drag || e.pointerId !== drag.pointer) return;
      const box = at("canvas").getBoundingClientRect();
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
      if (shown() && cam.view.using) drawWords();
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
      const box = at("coming");
      const live = rate !== NO_RATE && !!feed && !cam.view.sees;
      if (!live && box.hidden) return;
      const time = performance.now();
      if (live && !box.hidden && time - rated < SECOND) return;
      const turned = live === box.hidden;
      rated = time;
      box.hidden = !live;
      const size = live && lines ? quality(lines) : "";
      put(at("lines"), size);
      put(at("fps"), live ? rate + " fps" : "");
      // Some screen readers say a description again when it changes under the keyboard.
      if (!turned && document.activeElement === picture) return;
      put(at("coming-hint"), live ? (size && size + ", ") + rate + " pictures a second." : "");
    }

    /* the preview: asked for only while it is seen and an app uses the camera */

    let feed = 0; // the number of the loop that asks, 0: none
    let feeds = 0;

    function clearPicture() {
      at("canvas").getContext("2d").clearRect(0, 0, 640, 360);
    }

    function watch() {
      const wanted = shown() && !document.hidden && !!cam.view && cam.view.using;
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
          if (feed === mine) at("canvas").getContext("2d").drawImage(image, 0, 0, 640, 360);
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

    at("middle").addEventListener("click", () => cam.tell("camera_middle"));
    at("out").addEventListener("click", () => step(false));
    at("in").addEventListener("click", () => step(true));
    slider.addEventListener("input", () => zoomTo(totalAt(Number(slider.value))));
    slider.addEventListener("keydown", (e) => {
      const up = e.key === "ArrowRight" || e.key === "ArrowUp";
      if (!up && e.key !== "ArrowLeft" && e.key !== "ArrowDown") return;
      e.preventDefault();
      step(up);
    });

    return {
      draw() {
        if (!zoom()) want = null;
        drawPicture();
        drawZoom();
      },
      watch,
      // The words are said anew.
      open() {
        said = "";
      },
      shut() {
        drag = null;
        picture.classList.remove("held");
        clearTimeout(fading);
        watch();
      },
    };
  }

  return { bind, icon, pictureHtml, zoomHtml, kind, put, quality, times };
})();
