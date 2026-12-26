# Tether

One app for the PC and the phone. This repository holds the app; the PC half is first.

## What works now (0.4.0, PC)

- Icon near the clock with a small menu, one copy at a time, optional start with Windows.
- Phone audio: the PC plays the phone's sound over Bluetooth, connects by itself at
  start-up, after sleep and when the phone is back, and retries more slowly each time.
- Clipboard history: text, pictures and files, kept encrypted with a key tied to the
  Windows sign-in. A popup at the typing position with search, pasting, pasting several
  together, plain text, Save image and a Saved tab. Old items are cleaned by age and size.
- Search also finds pictures by the words in them. Windows' own text reader does it on the
  PC, in a second Tether process that ends when it is done; nothing is sent anywhere.
- Opens with Win+Alt+V. Taking Win+V over from Windows is opt-in.
- Phone control: pairing by code, power, sound, screens and lights from the phone.
- Clipboard sync with the paired phone, over the encrypted link on the home network. The
  PC side is done; the phone app does not sync yet. The protocol is in
  `docs/sync-protocol.md`.
- Settings window. The theme follows Windows, or is Dark, Black or Light.

## Layout

| Folder | What it is |
|---|---|
| `crates/tether-core` | Platform-free logic: settings, reconnect rules, log. |
| `crates/tether-clip` | The clipboard history: encryption, store, cleaning, search. |
| `crates/tether-sync` | Clipboard sync: what wins, the PC end and the phone end. |
| `crates/tether-win` | Windows calls: Bluetooth audio, clipboard, shortcut, paste, Win+V. |
| `app` | The Tauri app: tray, popup, settings window, installer. |
| `app/ui-test` | Checks of the pages in a browser, with the app part faked. |
| `ci` | The check that installs and drives the app on a Windows machine. |

## Build

On Windows, with Rust and Node:

    cargo test --workspace
    cd app && npx @tauri-apps/cli@2 build

The installer lands in `target/release/bundle/nsis/`. It installs for the current user
only and needs no admin rights. On Linux, `cargo test` runs the logic tests and
`node app/ui-test/test.js` the page checks.

See `docs/NOT-TESTED.md` for what only the real PC and phone can prove.

Inter font: SIL Open Font License, `app/ui/Inter-LICENSE.txt`.
