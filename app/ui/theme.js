"use strict";
// Black is Dark plus this mark on the root; black.css has its colors. It is set before
// anything is drawn: the program leaves `startBlack` when it makes the window, and calls
// setBlack when the choice changes (src/theme.rs).
window.setBlack = (on) => document.documentElement.toggleAttribute("data-black", on);
window.setBlack(window.startBlack === true);
