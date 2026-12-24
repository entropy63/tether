# Tether

One app for the PC and the phone. This repository holds the app; the PC half is first.

## What works now (0.1.0, PC)

- Icon near the clock with a small menu, one copy at a time, optional start with Windows.
- Settings window (dark and light, follows Windows). It exists only while open.
- Phone audio: the PC plays the phone's sound over Bluetooth, connects by itself at
  start-up, after sleep and when the phone is back, and retries more slowly each time.

## Layout

| Folder | What it is |
|---|---|
| `crates/tether-core` | Platform-free logic: settings, reconnect rules, log. Tested anywhere. |
| `crates/tether-win` | Windows calls: Bluetooth audio, sleep and wake. |
| `app` | The Tauri app: tray, settings window, installer. |
| `ci` | The check that installs and runs the app on a Windows machine. |

Later parts (clipboard, PC control, FDM, the core shared with the phone) each get their
own crate under `crates/` and, where they need one, their own settings page.

## Build

On Windows, with Rust and Node:

    cargo test --workspace
    cd app && npx @tauri-apps/cli@2 build

The installer lands in `target/release/bundle/nsis/`. It installs for the current user
only and needs no admin rights. On Linux, `cargo test` runs the logic tests.

See `docs/NOT-TESTED.md` for what only real hardware can prove.

Inter font: SIL Open Font License, `app/ui/Inter-LICENSE.txt`.
