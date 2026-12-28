# Tether

One app for the PC and the phone. This repository holds both.

## What works now (PC 0.13.0, phone 0.10.0)

- Icon near the clock with a small menu, one copy at a time, optional start with Windows.
- Phone audio: the PC plays the phone's sound over Bluetooth, connects by itself at
  start-up, after sleep and when the phone is back, and retries more slowly each time.
- Clipboard history: text, pictures and files, kept encrypted with a key tied to the
  Windows sign-in. A popup at the typing position with search, pasting, pasting several
  together, plain text, Save image and a Saved tab. Old items are cleaned by age and size.
- Search also finds pictures by the words in them. Windows' own text reader does it on the
  PC, in a second Tether process that ends when it is done; nothing is sent anywhere.
- Opens with Win+Alt+V. Taking Win+V over from Windows is opt-in.
- Phone control: pairing by code, power, sound, microphone, screens, lights, touchpad and
  keyboard from the phone. The phone lists the apps of the PC's Start menu and opens them there
  (`docs/phone-apps.md`).
- The phone is an air mouse too: turned in the hand, it moves the PC's pointer. Its preview of
  the PC's screen goes up to 1440p.
- The phone is an Xbox 360 controller for the PC's games. That needs the driver ViGEmBus on the
  PC, which you install yourself; the settings say when it is missing and where to get it.
- Clipboard sync with the paired phone, over the encrypted link on the home network. The
  protocol is in `docs/sync-protocol.md`.
- Settings window. The theme follows Windows, or is Dark, Black or Light.

## Layout

| Folder | What it is |
|---|---|
| `crates/tether-core` | Platform-free logic: settings, reconnect rules, log. |
| `crates/tether-clip` | The clipboard history: encryption, store, cleaning, search. |
| `crates/tether-sync` | Clipboard sync: what wins, the PC end and the phone end. |
| `crates/tether-win` | Windows calls: Bluetooth audio, clipboard, shortcut, paste, Win+V. |
| `crates/tether-wake` | A helper for a computer that stays at home: wakes the PC when the phone asks over Tailscale. Built by `ci/build-wake.sh`. |
| `app` | The Tauri app: tray, popup, settings window, installer. |
| `app/ui-test` | Checks of the pages in a browser, with the app part faked. |
| `android` | The phone app. |
| `ci` | The check that installs and drives the app on a Windows machine, and the one that asks a phone whether it accepts a release APK. |

## Build

On Windows, with Rust and Node:

    cargo test --workspace
    cd app && npx @tauri-apps/cli@2 build

The installer lands in `target/release/bundle/nsis/`. It installs for the current user
only and needs no admin rights. On Linux, `cargo test` runs the logic tests and
`node app/ui-test/test.js` the page checks.

See `docs/NOT-TESTED.md` for what only the real PC and phone can prove.

Inter font: SIL Open Font License, `app/ui/Inter-LICENSE.txt`.
