# Tether

One app for the PC and the phone. This repository holds both.

## What works now (PC 0.22.0, phone and tablet 0.19.0)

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
- While a phone or tablet shows the PC's screen, it can also give that screen another resolution, or
  its own shape in full screen (`docs/match-shape.md`). The PC goes back to its own when the preview
  closes, and also before Tether lets it sleep, restart or shut down. Off until you allow it in Tether
  on the PC.
- "Black screens" in the phone's Power box: all monitors show only black while you go on using the PC
  from the phone. Press it again, or Esc on the PC, to go back. The monitors stay on. The pointer, the
  Start menu, notifications and Windows' own questions can still be seen on them.
- The phone is an Xbox 360 controller for the PC's games. That needs the driver ViGEmBus on the
  PC, which you install yourself; the settings say when it is missing and where to get it.
- Clipboard sync with the paired phone, over the encrypted link on the home network. The
  protocol is in `docs/sync-protocol.md`.
- Claude on the same PC can use Tether as a tool: sound, apps, screens, lights and the phone, and
  with a switch of its own each also power and the clipboard history. Off until you allow it; see
  "Tether for Claude" below.
- Up to eight phones and tablets on one PC. A new one can be added from a phone that is paired.
- The song that plays, with its picture, on Home of the phone and in the small window at the PC's clock. Stats with the
  last minute. Home on the phone can be arranged: move, resize, remove and add back its boxes.
- The downloads of Gopeed Custom on the phone and tablet: see them, add a link, a magnet or a torrent (also by
  sharing it to Tether), pause, go on, unpack, and a notice when one has finished. This needs the download
  manager Gopeed Custom on the PC; the ordinary Gopeed does not work. Off until you turn on "Downloads on your
  phones" in Tether's settings on the PC (`docs/downloads.md`).
- Two ways to remove a download that is not finished: take it off the list and keep what has arrived, or delete
  the file too. Keeping it needs the newest Gopeed Custom; with an older one the download can only be
  cancelled, and its file goes too.
- Files from the PC are saved in one folder of the phone: Download/Tether, until you choose Download or any other
  folder in Settings, also on an SD card. A change counts for files that come from then on. If the folder cannot
  be reached or is full, the file goes to Download/Tether and the notice says so.
- "Stop Tether in the background" in the phone's settings: no sync, no notice and no waiting for the PC until you
  turn it on again. Tether still controls the PC while it is open.
- The phone or tablet as this PC's webcam, for the apps on the PC that use a camera: front or back, each lens by
  itself, 360p to 4K and up to 60 pictures a second as far as that lens gives it, zoom, and moving the
  picture while zoomed in. Home
  network only. The phone starts its camera only while an app on the PC uses it or you turned it on
  in Tether on the PC, and shows that it is on. There you can also take photos in the full quality of its camera and record
  with sound; they are saved on the PC in Pictures\Tether and Videos\Tether, or where you choose. Of
  several devices it is the one that was chosen last. Off until you switch it on, in Tether's settings on the PC
  and in those of the phone. It needs Windows 11, and Windows asks once for an administrator's yes, to put the
  camera part in its place (`docs/camera.md`). What was not tried yet is in
  `docs/NOT-TESTED.md`.
- Optional, off at first, each with Windows' administrator question: windows that run as
  administrator controlled from the phone, and the processor's temperature (needs the driver PawnIO).
- Settings window. The theme follows Windows, or is Dark, Black or Light.

## Tether for Claude

Settings, page Claude:

1. Turn on "Let Claude use Tether". Two more switches add power (lock, sleep, restart, shut down,
   timer) and the clipboard history. That one lets Claude read what you copied. It can include
   passwords, and it is sent to Claude.
2. Copy the line for Claude Code into a terminal, or the few lines for Claude's desktop app into
   its settings file. Tether changes no settings of Claude itself. If Tether does not show up in the
   desktop app, the app may read another file of the same name: look for
   `claude_desktop_config.json` in the folder `%LOCALAPPDATA%\Claude-Data`.
3. Ask Claude: "set the volume to 30", "is my phone charged?", "send this file to my phone".

Claude starts `tether.exe --mcp`, which speaks MCP and passes every question to the running
Tether through a local pipe that only your own Windows account can open. The running Tether checks
each one again. Nothing listens on the network. While the switch is off there is no pipe, and
switching off counts at once: a timer that Claude set is cancelled with it, one from the phone
stays. While Claude's timer runs, the page shows it with a button to cancel it. Claude Code asks you
before every call that uses power, sets a timer or reads the clipboard history, also where you
allowed the tool for good. It does not ask before Claude cancels a timer: Claude can cancel only one
that it set itself, never yours. Claude never gets the mouse, the keyboard, the screen's picture or
resolution, the camera, pairing, or Tether's settings. A display scale that Claude sets while a phone
has given the screen another size goes back with that size, and Claude is told so. Files that look like keys or passwords, programs and
installers are not sent. The page also lists the last 20 things Claude did, and under them older
ones from the last hour with power, the timer, the clipboard or a sent file. The same again and
again is one line with a count.

To try the built program against a pretend Tether, without touching an installed one:

    cargo build --release -p tether
    cargo build -p tether-mcp --example pretend-tether
    node ci/mcp-run.js target/release/tether.exe target/debug/examples/pretend-tether.exe

## Layout

| Folder | What it is |
|---|---|
| `crates/tether-actions` | The one list of what others may ask Tether to do, with its limits. |
| `crates/tether-mcp` | Tether for Claude: `tether.exe --mcp`, the pipe, and the rules behind it. |
| `crates/tether-core` | Platform-free logic: settings, reconnect rules, log. |
| `crates/tether-clip` | The clipboard history: encryption, store, cleaning, search. |
| `crates/tether-sync` | Clipboard sync: what wins, the PC end and the phone end. |
| `crates/tether-win` | Windows calls: Bluetooth audio, clipboard, shortcut, paste, Win+V. |
| `app` | The Tauri app: tray, popup, settings window, installer. |
| `app/ui-test` | Checks of the pages in a browser, with the app part faked. |
| `android` | The phone app. |
| `ci` | The check that installs and drives the app on a Windows machine, and the one that asks a phone whether it accepts a release APK. |

## Build

On Windows, with Rust and Node:

    cargo test --workspace
    cargo test -p tether --bin tether
    cargo build -p tether-camera --profile camera-dll
    export TETHER_CAMERA_DLL="$PWD/target/camera-dll/tether_camera.dll"
    cd app && npx @tauri-apps/cli@2 build

The second line runs the tests of the program itself, which the first leaves out. The next two (for Git
Bash) put the camera part into the program, so that a phone can be this PC's webcam. Without them Tether
works and shows nothing of a camera.

The installer lands in `target/release/bundle/nsis/`. It installs for the current user
only and needs no admin rights. On Linux, `cargo test` runs the logic tests and
`node app/ui-test/test.js` the page checks.

See `docs/NOT-TESTED.md` for what only the real PC and phone can prove.

Inter font: SIL Open Font License, `app/ui/Inter-LICENSE.txt`. The PawnIO module that reads the
processor's temperature: LGPL-2.1, `app/Third-party-notices.txt`, which is installed with Tether.
