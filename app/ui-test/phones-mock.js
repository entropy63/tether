// The Phones page's part of the stand-in for window.__TAURI__ (loaded after
// mock.js; other commands go on to it). Not part of the app.
(() => {
  "use strict";
  const config = (window.__MOCK_CONFIG && window.__MOCK_CONFIG.phones) || {};
  const copy = (v) => JSON.parse(JSON.stringify(v));

  // A picture that looks like a code: fixed pattern, black on white.
  function picture() {
    let cells = "";
    for (let y = 0; y < 33; y++) {
      for (let x = 0; x < 33; x++) {
        const corner = (cx, cy) => {
          const d = Math.max(Math.abs(x - cx - 3), Math.abs(y - cy - 3));
          return d <= 3 ? d !== 2 : d === 4 ? false : null;
        };
        const eye = corner(0, 0) ?? corner(26, 0) ?? corner(0, 26);
        if (eye ?? (x * 7 + y * 13 + x * y) % 5 < 2) cells += `M${x + 4} ${y + 4}h1v1h-1z`;
      }
    }
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 41 41" width="200" height="200">` +
      `<rect width="41" height="41" fill="#fff"/><path d="${cells}" fill="#000"/></svg>`;
    return "data:image/svg+xml;base64," + btoa(svg);
  }

  const phone = (o) => Object.assign({
    id: "ab".repeat(32), name: "Galaxy S23 Ultra", paired_at: Date.UTC(2026, 11, 24, 12) / 1000, connected: true,
    battery: null, own: null, added_with: null, added: [],
  }, o);

  const state = {
    phones: (config.phones || []).map(phone),
    rule: !!config.rule,
    code: null,
    seconds: config.seconds || 120,
    lights: config.noLights ? null : { effect: "Solid Color", color: "#F6000F" },
    tv: Object.assign({
      screen: "second_only", lights: "off", sound: null,
      outputs: [{ id: "spk", name: "Speakers (Realtek)" }, { id: "tv", name: "Living room TV" }],
      color: { effect: "Solid Color", color: "#F6000F" }, missing: false,
    }, config.tv),
    screen: !!config.screen,
    // Phones may use administrator windows. `null`: there is no such switch here.
    admin: config.admin === null ? null : Object.assign({ says: "off", wait: 0 }, config.admin),
    // Phones may see the processor's temperature, and how its driver's button is.
    heat: config.heat === null ? null : Object.assign({ says: "off", on: false, install: "idle", wait: 0 }, config.heat),
    // Undefined: no monitor here can take a phone's shape.
    shape: config.shape ?? null,
    shape_sizes: !!config.shapeSizes,
    // The bar: a monitor has a phone's shape now.
    shaped: !!config.shaped,
    // The size a phone has set, and what Windows did not put back.
    size: config.size || null,
    on: config.on || null,
    note: config.note || null,
    watched: config.watched !== false,
    key_lost: !!config.keyLost,
    public_network: !!config.publicNetwork,
    away_missing: !!config.awayMissing,
    question: null,
    refuse: !!config.refuse,
    // How the driver behind the gamepad is.
    driver: config.driver || "ready",
    // The download manager. `null`: not on this PC.
    down: config.down === null ? null
      : Object.assign({ on: false, says: "running", path: "D:\\Tools\\Gopeed Custom\\gopeed.exe" }, config.down),
    // "Find my phone": whether a rung phone picks up, and what the tray left to say.
    picksUp: config.picksUp !== false,
    notice: config.notice || null,
  };

  const view = (needRule = false) => copy({
    phones: state.phones,
    full: state.phones.length >= 8,
    code: state.code,
    lights: state.lights,
    tv: state.tv,
    screen: state.screen,
    admin: state.admin,
    heat: state.heat,
    shape: state.shape,
    shape_sizes: state.shape_sizes,
    note: state.note,
    note_back: !!state.note && state.shaped,
    key_lost: state.key_lost,
    need_rule: needRule,
    rule_missing: state.phones.length > 0 && !state.rule,
    rule_left: !state.phones.length && !state.code && state.rule,
    public_network: state.public_network,
    away_missing: !!state.away_missing,
    question: state.question,
  });

  const show = () => {
    state.code = { picture: picture(), seconds: state.seconds };
    state.key_lost = false;
  };

  const commands = {
    phones_state: () => view(),
    phones_pair() {
      if (!state.rule) return view(true);
      show();
      return view();
    },
    phones_allow() {
      if (state.refuse) throw "Windows did not get permission to add the rule, so no code is shown.";
      state.rule = true;
      show();
      return view();
    },
    phones_allow_away() {
      state.away_missing = false;
      return view();
    },
    phones_cancel() {
      state.code = null;
      state.question = null;
      return view();
    },
    phones_leave: () => commands.phones_cancel(),
    phones_answer({ id, allow }) {
      const asked = state.question;
      if (!asked || asked.id !== id || (allow && asked.wait)) return view();
      state.question = null;
      if (allow) state.phones.push(phone({ name: asked.becomes || asked.name }));
      return view();
    },
    phones_ring({ id }) {
      const rung = state.phones.find((p) => p.id === id);
      if (!rung || !rung.connected) throw "This device is not connected.";
      return state.picksUp;
    },
    ring_notice() {
      const notice = state.notice;
      state.notice = null;
      return notice;
    },
    phones_remove({ id, withAdded }) {
      const gone = state.phones.find((p) => p.id === id);
      const too = withAdded ? gone.added : [];
      state.phones = state.phones.filter((p) => p !== gone && !too.includes(p.name));
      return view();
    },
    phones_rename({ id, name }) {
      const p = state.phones.find((o) => o.id === id);
      const own = p.own || p.name;
      const next = name.trim() || own;
      if (state.phones.some((o) => o !== p && o.name.toLowerCase() === next.toLowerCase())) {
        throw next + " is already used for another device.";
      }
      Object.assign(p, { name: next, own: next === own ? null : own });
      return view();
    },
    phones_remove_rule() {
      state.rule = false;
      return view();
    },
    phones_set_tv({ screen, lights, sound }) {
      const output = state.tv.outputs.find((o) => o.id === sound) ||
        (state.tv.sound && state.tv.sound.id === sound ? state.tv.sound : null);
      if (sound && !output) throw "That sound output is not there any more.";
      Object.assign(state.tv, { screen, lights, sound: output });
      return view();
    },
    phones_set_tv_color({ effect, color }) {
      if (!effect.trim()) throw "Type the name of an effect.";
      state.tv.color = { effect: effect.trim(), color };
      return view();
    },
    phones_set_screen({ on }) {
      state.screen = on;
      return view();
    },
    async phones_set_admin({ on }) {
      if (!on) {
        state.admin.says = "off";
        return view();
      }
      // As in Rust: a phone has used this PC since the page was drawn.
      if (state.admin.wait) return view();
      state.admin.says = "starting";
      if (config.asks) {
        window.__mock.emit("phones", null);
        await new Promise((r) => { window.__phones.windows = r; });
        if (state.admin.says !== "starting") return view();
      }
      state.admin.says = config.answer || "on";
      window.__mock.emit("phones", null);
      return view();
    },
    phones_set_heat({ on }) {
      if (on && state.heat.wait) return view();
      Object.assign(state.heat, { on, says: on ? "on" : "off" });
      window.__mock.emit("phones", null);
      return view();
    },
    // Takes until the test lets each step go on.
    async phones_install_driver() {
      if (state.heat.wait) return view();
      for (const step of ["downloading", "installing"]) {
        window.__phones.heat({ install: step });
        await new Promise((r) => { window.__phones.step = r; });
      }
      const install = (config.installs || ["done"]).shift();
      window.__phones.heat(install === "done" ? { install, says: "off" } : { install });
      return view();
    },
    phones_clean_driver: () => commands.phones_install_driver(),
    phones_set_shape({ on }) {
      state.shape = on;
      return view();
    },
    phones_forget_shapes() {
      if (config.keepsSizes) throw "Not all of them could be removed. Turn on every monitor, close what fills the screen, and try again.";
      state.shape_sizes = false;
      return view();
    },
    screen_shape: () => ({
      back: state.shaped, watched: state.watched, size: state.size, on: state.on,
      note: state.note || (state.shaped && !state.watched ? "The screen is not as it was before" : null),
    }),
    screen_shape_back() {
      state.shaped = false;
      state.size = state.note = null;
      window.__mock.emit("phones", null);
      return null;
    },
    screen_settings: () => null,
    screen_leave() {
      state.note = null;
      window.__mock.emit("phones", null);
      return null;
    },
    screen_stop: () => null,
    phones_gamepad() {
      if (state.driver === "fails") throw "Something went wrong.";
      return state.driver;
    },
    phones_gamepad_page: () => null,
    phones_downloads: () => copy(state.down),
    phones_set_downloads({ path }) {
      const { down } = state;
      if (path && path !== down.path) return copy(down);
      down.on = !!path;
      if (down.on && down.says === "another") down.says = "running";
      if (config.notSaved) throw "This is on, but only until Tether ends: the choice could not be saved. Is the disk full?";
      return copy(down);
    },
    phones_set_lights({ effect, color }) {
      if (!effect.trim()) throw "Type the name of an effect.";
      state.lights = { effect: effect.trim(), color };
      return view();
    },
  };

  const inner = window.__TAURI__.core.invoke;
  window.__TAURI__.core.invoke = async (cmd, args) => {
    if (!commands[cmd]) return inner(cmd, args);
    window.__mock.calls.push({ cmd, args: args === undefined ? undefined : copy(args), at: performance.now() });
    return commands[cmd](args || {});
  };
  // The sharing bar has only this.
  window.__TAURI_INTERNALS__ = { invoke: window.__TAURI__.core.invoke };
  // What a phone would do.
  let questions = 0;
  window.__phones = {
    // A monitor took the phone's shape, or has its own again.
    shape(on, watched = true) {
      state.shaped = on;
      state.watched = watched;
    },
    // How the switch for administrator windows is now.
    admin(is) {
      Object.assign(state.admin, is);
      window.__mock.emit("phones", null);
    },
    // How the switch for the temperature and its driver are now.
    heat(is) {
      Object.assign(state.heat, is);
      window.__mock.emit("phones", null);
    },
    // The download manager is another way now, and the page does not know.
    down(is) {
      Object.assign(state.down, is);
    },
    // A phone uses this PC, and the page does not know.
    uses(wait) {
      for (const one of [state.admin, state.heat]) if (one) one.wait = wait;
    },
    // The name of the screen that has the size.
    on(name) {
      state.on = name;
    },
    // "Find my phone" was pressed in the tray and nothing picked up.
    unanswered(text) {
      state.notice = text;
      window.__mock.emit("ring-notice", null);
    },
    // A paired phone leaves without the page asking for it.
    disconnect() {
      for (const p of state.phones) p.connected = false;
      window.__mock.emit("phones", null);
    },
    charge(n, battery) {
      state.phones[n].battery = battery;
      window.__mock.emit("phones", null);
    },
    // One of them was removed elsewhere.
    leaves(n) {
      state.phones.splice(n, 1);
      window.__mock.emit("phones", null);
    },
    // A phone has shown the right code and waits for the person.
    // `wait`: one that is paired already has just used the PC.
    // `becomes`: the name it gets, where another device has this one.
    ask(name, wait = false, becomes = null) {
      state.code = null;
      state.question = { id: ++questions, name, wait, becomes };
      window.__mock.emit("phones", null);
    },
    // That was long enough ago.
    waited() {
      state.question.wait = false;
      window.__mock.emit("phones", null);
    },
    // Nobody answered in time.
    giveUp() {
      state.question = null;
      window.__mock.emit("phones", null);
    },
    // A paired one let another one in: nothing on this page did it.
    adds(n, o) {
      const by = state.phones[n];
      by.added = [...by.added, o.name];
      state.phones.push(phone({ added_with: by.name, ...o }));
      window.__mock.emit("phones", null);
    },
    pair(o) {
      state.code = null;
      state.phones.push(phone(o));
      window.__mock.emit("phones", null);
    },
    // The person installed something, which tells the page nothing.
    setDriver(driver) {
      state.driver = driver;
    },
    // A phone wanted to be the gamepad and could not.
    padRefused(driver) {
      state.driver = driver;
      window.__mock.emit("gamepad", null);
    },
    expire() {
      state.code = null;
    },
  };
})();
