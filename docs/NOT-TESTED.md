# Not tested

The Windows test run (`ci/smoke.ps1`, Windows Server 2025) installs the app, copies,
opens the popup with real key presses, pastes into a real window, restarts Explorer,
uses Win+V and uninstalls. What it cannot show:

## Clipboard history

- Windows 11, and copies from real programs (browsers, Office, password managers,
  the Snipping Tool). The test copies with .NET.
- Keeping formatting when pasting rich text, and "Plain text".
- Where the popup appears next to the text caret in real programs, on two screens and
  at other than 100% scale.
- Pasting into a program that runs as administrator (Tether says so instead).
- Changing the shortcut, the Win+V switch and "Save a text" through the real window.
  The pages are tested in a browser with the app part faked; the Windows calls behind
  Win+V are tested on their own.
- Upgrading an installed 0.1.0. That its settings file is read is a unit test.
- A damaged or locked history on real Windows (unit tests only).

## Phone audio (needs the real PC and phone)

- The phone's sound actually playing on the PC.
- Listing the paired phone in the drop-down.
- Connecting by itself after a restart, after sleep, and after walking out of range.
- Whether Windows reports "phone nearby" (if not, the retry timer still reconnects,
  at most 2 minutes late).
- What Windows answers when another receiver app already holds the phone. Tether shows
  the "close the other app" advice only when Windows says "denied".
