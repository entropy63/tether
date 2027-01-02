// The camera's part of the stand-in for window.__TAURI__ (docs/camera-page.md), loaded after the
// other mocks. Without `camera` in the config there is none, as on a Windows that cannot. Not part
// of the app.
(() => {
  "use strict";
  const config = (window.__MOCK_CONFIG && window.__MOCK_CONFIG.camera) || { possible: false };
  const copy = (v) => JSON.parse(JSON.stringify(v));

  const PHONE = { id: "5f0c", name: "My phone", tablet: false, stands: "ready" };
  const TABLET = { id: "a91b", name: "My tablet", tablet: true, stands: "ready" };
  const LENSES = [{ id: "2", zoom: 60 }, { id: "0", zoom: 100 }, { id: "3", zoom: 300 }, { id: "4", zoom: 1000 }];
  const ALL = { x: 0, y: 0, w: 1000, h: 1000, upright: false };
  const CONTROLS = {
    front: false, sides: ["front", "back"], lenses: LENSES, lens: "0",
    qualities: [360, 540, 720, 1080, 1440, 2160], quality: 720,
    rates: [0, 15, 24, 30], rate: 30, rate_most: null, auto: false, zoom: null, moves: true, part: null,
  };
  // `controls` of a test are laid over these; `null` stays null. `exact`: this view as it is.
  const view = config.exact ? copy(config.exact) : {
    possible: true, on: true, installed: true, busy: null, problem: null, note: null, using: false, sees: null,
    reopen: false, chosen: PHONE.id, devices: [PHONE, TABLET], ...copy(config),
    controls: config.controls === null ? null : { ...copy(CONTROLS), ...copy(config.controls || {}) },
  };
  if (!config.exact && view.using && view.controls) {
    view.controls.zoom = view.controls.zoom || { now: 100, least: 100, most: 800 };
    view.controls.part = view.controls.part || copy(ALL);
  }

  const SIXTY = 1080; // the most lines at 60
  let oldPart = !!config.old; // the camera part that is in place knows only 30

  let from = null; // the part when the drag began
  const lensZoom = () => (view.controls.lenses.find((l) => l.id === view.controls.lens) || { zoom: 100 }).zoom;
  const inside = (v, size) => Math.round(Math.max(0, Math.min(1000 - size, v)));
  function zoomTo(total) {
    const c = view.controls;
    const { part } = c;
    c.zoom.now = Math.max(c.zoom.least, Math.min(c.zoom.most, total));
    if (c.auto) c.lens = c.lenses.filter((l) => l.zoom <= c.zoom.now).at(-1).id;
    const size = Math.min(1000, (1000 * lensZoom()) / c.zoom.now);
    const middle = c.auto || !c.moves;
    const x = middle ? 500 : part.x + part.w / 2;
    const y = middle ? 500 : part.y + part.h / 2;
    c.part = { ...part, x: inside(x - size / 2, size), y: inside(y - size / 2, size), w: Math.round(size), h: Math.round(size) };
  }

  // The room of the drawings, as the camera sees it now.
  const ROOM = `<rect x="-400" y="-400" width="1120" height="540" fill="#33406b"/><rect x="-400" y="140" width="1120" height="400" fill="#26305a"/>
<rect x="22" y="20" width="74" height="62" rx="3" fill="#8fb7e8"/><path d="M59 20v62M22 51h74" stroke="#dfe8fb" stroke-width="3"/><path d="M22 72q18-14 37 0t37-3v13H22z" fill="#5f8f78"/>
<rect x="222" y="34" width="84" height="5" fill="#a98560"/><g fill="#d98a6a"><rect x="228" y="14" width="8" height="20"/><rect x="246" y="17" width="7" height="17"/></g><rect x="237" y="10" width="8" height="24" fill="#e0c36c"/><rect x="254" y="12" width="9" height="22" fill="#6bb5a5"/><path d="M282 34v-7h14v7z" fill="#c8d2f0"/><path d="M289 27q-10-4-9-15 9 3 9 15 0-13 9-17 2 12-9 17z" fill="#5fae7c"/>
<rect x="238" y="66" width="52" height="38" rx="2" fill="#1f2950" stroke="#a98560" stroke-width="3"/><path d="M242 100l14-18 10 11 7-7 13 14z" fill="#7a8fd0"/>
<path d="M92 180q2-44 44-50h34q42 6 46 50z" fill="#7566d6"/><path d="M140 112h28v20q-14 12-28 0z" fill="#c98f6e"/><ellipse cx="154" cy="86" rx="27" ry="34" fill="#dca583"/><path d="M125 88q-6-46 30-46 34 0 28 46-4-22-16-28-20 8-36 4-5 8-6 24z" fill="#33231f"/><g fill="#33231f"><circle cx="144" cy="88" r="2.6"/><circle cx="165" cy="88" r="2.6"/></g><path d="M145 104q9 7 18 0" stroke="#8c4f3c" stroke-width="2.4" fill="none"/>`;
  async function jpeg() {
    const { zoom, part } = view.controls;
    const w = 32000 / zoom.now;
    const lens = 32000 / lensZoom();
    const x = 160 - lens / 2 + ((part.x + part.w / 2) / 1000) * lens - w / 2;
    const y = 90 - (lens * 9) / 32 + ((part.y + part.h / 2) / 1000) * ((lens * 9) / 16) - (w * 9) / 32;
    const svg = config.white ? `<rect x="-999" y="-999" width="2999" height="2999" fill="#fff"/>` : ROOM;
    const img = new Image();
    img.src = "data:image/svg+xml;base64," + btoa(
      `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360" viewBox="${x} ${y} ${w} ${(w * 9) / 16}">${svg}</svg>`);
    await img.decode();
    const c = document.createElement("canvas");
    c.width = 640;
    c.height = 360;
    c.getContext("2d").drawImage(img, 0, 0, 640, 360);
    return new Promise((r) => c.toBlob(async (b) => r(new Uint8Array(await b.arrayBuffer())), "image/jpeg", 0.9));
  }

  const mine = (device) => device === view.chosen;
  const change = (f) => (args) => {
    if (mine(args.device)) f(args, view.controls);
    return copy(view);
  };
  let number = 0;
  // As app/src/camera.rs: the number, the rate (none while words stand) and the lines, the picture.
  function answer(of, picture) {
    const out = new Uint8Array(8 + picture.length);
    const head = new DataView(out.buffer);
    head.setUint32(0, of, true);
    head.setUint16(4, view.sees || mock.fps === null ? 0xffff : mock.fps, true);
    head.setUint16(6, mock.lines, true);
    out.set(picture, 8);
    return out.buffer;
  }
  const commands = {
    camera_state: () => copy(view),
    async camera_switch({ on, install }) {
      if (on && !view.installed) {
        if (!install) throw "Windows has to allow this first.";
        view.busy = "installing";
        window.__mock.emit("camera");
        await new Promise((r) => { mock.windows = r; });
        view.busy = null;
        if (config.refuse) throw "Windows did not get permission, so the camera stays off.";
        view.installed = true;
      }
      view.on = on;
      if (on) view.problem = null;
      return copy(view);
    },
    // The join with the new camera part brings it; until then only here.
    async camera_update() {
      view.busy = "installing";
      window.__mock.emit("camera");
      await new Promise((r) => { mock.windows = r; });
      view.busy = null;
      if (config.refuse) throw "Windows did not get permission, so nothing was changed.";
      oldPart = view.update = false;
      return copy(view);
    },
    async camera_remove() {
      view.busy = "removing";
      window.__mock.emit("camera");
      await new Promise((r) => { mock.windows = r; });
      Object.assign(view, { busy: null, on: false, installed: false, note: "One file goes away when you restart this PC." });
      return copy(view);
    },
    camera_choose({ id }) {
      view.chosen = id;
      return copy(view);
    },
    camera_side: change(({ front }, c) => {
      c.front = front;
      if (config.frontOnly) Object.assign(c, { lenses: [{ id: "1", zoom: 100 }], lens: "1", auto: null });
    }),
    camera_lens: change(({ lens }, c) => {
      const { zoom } = c.lenses.find((l) => l.id === lens);
      if (c.auto) return zoomTo(zoom);
      c.lens = lens;
      if (c.zoom) Object.assign(c, { zoom: { now: zoom, least: zoom, most: zoom * 8 }, part: copy(ALL) });
      if (config.few && lens === "4") c.qualities = [360, 540, 720, 1080];
    }),
    camera_quality: change(({ lines }, c) => {
      view.reopen = view.using && lines > c.quality;
      c.quality = lines;
      if (c.rate === 60 && lines > SIXTY) Object.assign(c, { rate: 30, rate_most: null });
      view.update = oldPart && c.rate === 60;
    }),
    camera_rate: change(({ rate }, c) => {
      c.rate = rate;
      c.rate_most = rate === 60 ? SIXTY : null;
      if (rate === 60) c.quality = Math.min(c.quality, SIXTY);
      view.update = oldPart && rate === 60;
    }),
    camera_auto: change(({ on }, c) => {
      Object.assign(c, { auto: on, moves: !on, zoom: { ...c.zoom, least: on ? 60 : 100, most: on ? 3000 : 800 } });
      zoomTo(c.zoom.now);
    }),
    camera_zoom: change(({ total }, c) => c.zoom && zoomTo(total)),
    camera_move: change(({ right, down, begin }, c) => {
      if (!c.part || !c.moves) return;
      if (begin) from = { ...c.part };
      c.part.x = inside(from.x - right * from.w, from.w);
      c.part.y = inside(from.y - down * from.h, from.h);
    }),
    camera_middle: change((_, c) => {
      c.part.x = Math.round(500 - c.part.w / 2);
      c.part.y = Math.round(500 - c.part.h / 2);
    }),
    async camera_picture() {
      if (!view.using || mock.still) {
        if (mock.still) await new Promise((r) => setTimeout(r, 1000));
        return view.using ? answer(number, []) : new ArrayBuffer(0);
      }
      await new Promise((r) => setTimeout(r, mock.pace));
      const picture = mock.broken ? new Uint8Array([1, 2, 3]) : mock.same || await jpeg();
      return answer(++number, picture);
    },
  };

  const inner = window.__TAURI__.core.invoke;
  window.__TAURI__.core.invoke = async (cmd, args) => {
    if (cmd === "tray_state") {
      const state = await inner(cmd, args);
      // An app from before has none.
      return config.none ? state : { ...state, camera: copy(view) };
    }
    if (!commands[cmd]) return inner(cmd, args);
    window.__mock.calls.push({ cmd, args: args === undefined ? undefined : copy(args), at: performance.now() });
    const places = ["camera_zoom", "camera_move"].includes(cmd);
    if (places) mock.most = Math.max(mock.most, ++mock.open);
    try {
      const wait = window.__mock.slow[cmd]?.shift() || (places ? mock.takes : 0);
      if (wait) await new Promise((r) => setTimeout(r, wait));
      if (window.__mock.fail[cmd]) throw window.__mock.fail[cmd];
      const answer = await commands[cmd](args || {});
      // An old answer that comes late.
      const late = mock.late;
      mock.late = 0;
      if (late) await new Promise((r) => setTimeout(r, late));
      return answer;
    } finally {
      if (places) mock.open -= 1;
    }
  };

  const mock = {
    view,
    late: 0, // how long the next answer is on its way
    takes: 0, // how long a zoom or a move takes
    open: 0, // those without an answer yet, and the most there ever were
    most: 0,
    pace: 33, // milliseconds from one picture to the next
    same: null, // the same picture each time, which costs nothing to make
    fps: config.fps === undefined ? 30 : config.fps, // of the video; null: not live
    lines: config.lines === undefined ? 720 : config.lines,
    jpeg,
    still: false, // no new picture comes
    broken: false, // what comes is none
    windows: null, // answers Windows' question
    // Something changed at the phone or in the app.
    set(next, controls) {
      Object.assign(view, next);
      if (controls) Object.assign(view.controls, controls);
      window.__mock.emit("camera");
    },
  };
  window.__camera = mock;
})();
