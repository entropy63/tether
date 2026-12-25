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

## Search inside pictures

- Real screenshots and photos: the Windows test run reads one picture of plain printed words
  in English. Handwriting, small print, photos and other languages are untried.
- A PC whose language has no "optical character recognition" installed: pictures are left
  unread, and search does not find them by their words.

## Clipboard sync

The rules run on two histories in one process and over the real encrypted link on one
machine. The Windows test run drives the installed app with a pretend phone
(`ci-tool`) on the same machine. What that cannot show:

- A real phone: the Android app does not sync yet.
- Home Wi-Fi: drops when the phone sleeps or changes network, and speed with large files.
- Two clocks that really differ (tests fake this).
- A full disk on real Windows.
- Folders are not transferred, and only plain text crosses (no rich formatting).

## Phone audio (needs the real PC and phone)

- The phone's sound actually playing on the PC.
- Listing the paired phone in the drop-down.
- Connecting by itself after a restart, after sleep, and after walking out of range.
- Whether Windows reports "phone nearby" (if not, the retry timer still reconnects,
  at most 2 minutes late).
- What Windows answers when another receiver app already holds the phone. Tether shows
  the "close the other app" advice only when Windows says "denied".

## Phone control (PC half)

The rules are tested against a pretend PC, over the real encrypted link on one machine.
No test sleeps, shuts down, locks or changes anything. Only the real PC and phone can
show that:

- Pairing from the phone's camera over home Wi-Fi, and Windows Firewall letting it in.
- The Windows question (UAC) when adding or removing the firewall rule, and saying no to it.
- Whether Windows shows its own firewall pop-up when the network is Public.
- The "network is Public" warning.
- Sleep, restart, shut down and lock, including on a PC with "Modern Standby".
- The answer reaching the phone before the PC sleeps or shuts down.
- The timer across a real sleep: that one slept through is dropped.
- Wake on LAN from the phone, after sleep and after shut down (the network card and BIOS decide).
- Volume, mute, play/pause and next track on real players.
- Choosing the sound output (an undocumented Windows interface).
- The four screen choices and TV mode with the real TV, including a TV that is switched off.
- SignalRGB lights off and on, without taking the focus from a full-screen game.
- "Pause connection" of phone audio from the phone.
- The "Allow this phone?" box with a real phone, including no answer for a minute.
- Pairing ending when the settings window is minimized or hidden.
- The uninstaller's offer to remove the firewall rule, and its permission prompt. A silent
  or passive uninstall leaves the rule.

