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

## Opening apps from the phone

Listing and icons were read from one real Windows 11 PC, and one desktop program was started
by its Start menu entry on a hidden desktop. What that did not show:

- That the new window comes to the front of the others.
- Starting an app from the Store, a game from a shop, or a program that needs
  administrator rights (Windows' question should show on the PC).
- That Windows' question about administrator rights reads as a locked PC (`unavailable`), and
  that a start that fails after 3 seconds is not told to the phone: both are meant so.
- A really locked PC, and entries whose files are on a network drive that is away: both are
  tested with a pretend PC only.
- A Windows part that hangs only after its answer, while its thread ends: that thread keeps one
  of the six places for reading, or for opening, until Tether is started again.
- Entries in other languages called "Hilfe" or "Désinstaller": those with a document or an
  uninstaller behind them are left out, the others stay.

## Screen preview in 1440p

The PC's half was tried on one Windows 11 PC with a 3840 x 2160 screen, sending to nobody.
The phone's half is tested with a pretend PC and without its video decoder. Only a real phone shows:

- That it decodes 2560 x 1440 at 30 and 60 frames a second, without a growing delay. Any phone
  has the choice; one whose decoder cannot do it stays at "Connecting…".
- Whether it looks sharper than 1080p, in the small picture and in full screen.
- Whether home Wi-Fi and Tailscale carry 13.6 Mbit/s, and what it costs the phone's battery.
- Screens wider than 16:9: at 1440 lines they are wider than 2560.

## Match phone

The monitor takes the phone's shape while its picture is in full screen, and everything Windows
keeps for its screens is as before once the preview is closed. `shape-trial.exe` did that on one real
second monitor of 2560 x 1440 at 170 Hz with an AMD card, for a few seconds each and without a phone:
1920 x 1200 in the middle, and 2560 x 1194, which it added to the driver's list and took out again.
The monitor kept its signal, both screens were as before in under half a second at the first try,
and so was what Windows had saved. Everything else ran against pretend monitors, with real processes
that were killed.

`shape-trial.exe` says what it would do; it does it only when it is told which monitor and which
part. Build it with `cargo build -p tether-control --example shape-trial`, and
then run the program itself, `target\debug\examples\shape-trial.exe`, in an ordinary PowerShell
window. Never start it through `cargo run` or from an agent's shell: whatever ends those ends the
trial and its second process in the same moment, and nobody puts the monitor back. Still open:

- The main monitor, at 240 Hz: that the driver takes the size for it too, and all of the below there.
- Another AMD card or driver, on which adding or removing a size might change the screens by itself,
  or make Windows save another layout. Tether puts both back if so.
- What it looks like, as nobody watched: whether the monitor goes black for a moment, that the strips
  above and below are black, and that nothing is stretched.
- Which size the capture sees, and how sharp the picture is on the phone.
- What becomes of windows and icons, and of a game in full screen. Icons are not put back.
- That a signal Tether hands back with all its numbers (another rate, or another size of signal)
  is taken. Windows was only asked whether it would.
- That the display scale comes back, and which one Windows chooses for the phone's shape.
- That HDR stays on, or is turned on again.
- That a size set for a while, by a game or a remote desktop, is told apart from a saved one,
  and what Windows goes back to when that program ends.
- That it is back after sleep, after the monitor was unplugged, and after another person signed in.
- "Forget phone shapes" with the real driver. The trial program took its size out by the same way.
- That the uninstaller takes the added sizes away. It asks nothing and gives up after five
  seconds; what is left then is deleted by hand in AMD Software, Display, Custom Resolutions.
- On a phone: that it fills the glass beside the camera, how long the picture takes to come, and
  that closing the preview in every way really ends the viewing.

## Match tablet, and Match behind the gamepad

All of it ran against pretend monitors only, with real processes that were killed. No real monitor has had a
tablet's shape, and no app asks for one that stands, or from the gamepad, yet. The messages are in
`docs/match-shape.md`.

`shape-trial.exe <monitor> --tablet` shows the shape of a standing tablet of 2800 x 1752 for 8 seconds, goes
back, and then does the same with a lying one. On a monitor of 2560 x 1440 these are 902 x 1440 and 2302 x 1440. It is never
the main monitor, and the rules above for starting it hold here too. Still open:

- Whether the driver adds a size so much narrower than the signal, whether Windows takes it, and whether the
  monitor shows it in the middle with black at the sides. If not, `UPRIGHT` in `app/src/shape.rs` turns it off.
- Whether Windows' settings and ordinary programs can be used at 902 columns, and which display scale Windows
  chooses. Tether's bar is made no wider than the screen; that was tried in its page, not on a narrow screen.
- How long the screen is black when the tablet is turned: the old shape goes back first.
- Which answer Windows gives for a real game: one that owns the screen, or a program as large as the screen.
  Many games that say "full screen" are the second. It is not told for each monitor either.
- What a game without borders does when the screen changes its size under it, there and back.
- That three seconds without the game are enough to tell its end from a short look at the desktop.
- Whether a game's protection against cheating minds.

## PC resolution

The phone chooses one of the sizes Windows lists for the screen it shows, for as long as the
preview is open. `shape-trial.exe` gave the second monitor 1920 x 1080 for a few seconds, and both
screens were as before at the first try. For the other sizes Windows was only asked whether it would
accept them on the signal the screen has now; it said yes to all. The rest ran against pretend screens.

Sizes above the screen's present signal are not offered. They would need another signal, and on a
monitor that does not take it the way back would be on the black screen.

`shape-trial.exe <monitor> --size 1920x1080` shows one listed size for 6 seconds and goes back. The
rules above for starting it hold here too. Still open:

- The main monitor, at 240 Hz.
- What it looks like, as nobody watched: whether the monitor goes black for a moment, and how sharp it is.
- Whether the display scale and HDR change with a size at all, and that they are back afterwards, also
  a scale that was changed on the phone meanwhile.
- A monitor that is switched off when the preview closes and is turned on later: Windows tells Tether
  that the screens changed, and it then gets its scale and HDR back. Only the pretend screens did that.
- A game or a remote desktop that sets a size while the note on the PC still stands: Tether leaves it.
- With something in full screen on the PC when the preview closes, also a film or a presentation, the
  size stays until that ends, and nothing says so, neither on the PC nor on the phone.
- What another program's window, a game or a remote desktop does with the new size.
- The bar on the PC, "Your phone or tablet set this screen to 1920 x 1080", at a real screen's edge, and with the
  name of a real screen when there are two.
- A laptop whose refresh rate changes by itself: the PC might say that the rate is not back though it is.
- That Windows tells Tether at once when someone changes the screen, and the note goes away by itself.
- On a phone: how long the picture is away after a choice, and that touches and the pointer land
  where they should at the new size.
- That the size is back about three seconds after the preview closes, the phone is locked, or the
  connection is lost.
- That the screen really is back before the PC sleeps, restarts or turns off, when the phone, a timer
  or Claude asked Tether for that. Tether waits four seconds for it at most, and then the PC does what
  was asked all the same. Sleep from Windows' own menu, from the power button or by itself does not
  wait: then the screen goes back when the preview ends.
- Which scale Windows shows when a screen that was switched off with a phone's size on it is back.
  Windows keeps steps from the scale it recommends, so another number may stand there than the phone
  chose. Tether cannot tell then whose it is: it stays, and the note on the PC says so.

## Clipboard sync

The rules run on two histories in one process and over the real encrypted link on one
machine. The Windows test run drives the installed app with a pretend phone
(`ci-tool`) on the same machine. What that cannot show:

- A real phone: the Android app does not sync yet.
- Home Wi-Fi: drops when the phone sleeps or changes network, and speed with large files.
- Two clocks that really differ (tests fake this).
- A full disk on real Windows.
- Folders are not transferred, and only plain text crosses (no rich formatting).

## Clipboard sync by stamps, and the copy before the update

The rules run with up to four devices at random against the real history, and a made-up history
of 0.14 and one of 0.21 go through the update. The real code of 0.14 and 0.21.0 was played against
the new one by hand, updated at random moments. What only the real devices can show:

- Whether Android allows second names for files in the app's folder. If not, up to 256 MB are
  copied and stay for 14 days; how long that takes at the first start.
- The first start with a real, large history, and the first round over Wi-Fi.
- How long the phone's list waits during that round on the phone itself. On a PC 5,000 texts take
  0.2 s on both sides together; a screen opened meanwhile shows the first 50 rows.
- An app stopped by Android in the middle of the first round.
- A power cut while the copy is made or put back. Each step is flushed before the next counts on it,
  which no test can show.
- PC, phone and tablet after a night asleep: the same list on all three.
- "Put back" and "Delete now" on a phone, with a made-up history on a test build.
- "Put back" and "Delete now" in the real window of the PC. "Put back" opens the history again in
  place, with Tether running. Only when another program holds a file of it does the row ask to close
  and start Tether; that is tested with a made-up history and a held file.
- The history set aside by "Put back" going away by itself after 14 real days.
- Battery over a day, compared with the version before.

## Tether for Claude

The built `tether.exe --mcp` was driven by a script that speaks MCP, against a pretend Tether with
the real pipe and the real rules (`ci/mcp-run.js`). What that did not show:

- Claude itself: that Claude Code and the desktop app take the lines from the settings, show the
  tools, and hear of a switch without being started again.
- That Claude's desktop app, installed from its own package, may open the pipe, and which file it
  reads. Its official guide names `%APPDATA%\Claude\claude_desktop_config.json`; users report others.
- That Claude Code really asks before each call for power, a new timer and the clipboard history. The
  mark for that is the one in its documents. Whether the desktop app minds it is not written there.
- The whole way with the real Tether: the switches in the real window, the Copy buttons there, and
  every tool on a real PC. The tools are tested on a pretend PC with the real controller.
- A real phone ringing, playing or getting a file because Claude asked for it. The PC cannot stop
  a phone that already rings: it stops with Stop on the phone, or by itself after a minute.
- Another Windows account, a second person signed in at the same time, and a PC on the network at
  the pipe. Its rights were read back from Windows, and one who hides who they are is turned away.
- Tether running as administrator while Claude does not, and the other way round.
- A file on a drive of the network, or one that another program swaps for another file between
  Tether's check and the phone fetching it.

## Phone audio (needs the real PC and phone)

- The phone's sound actually playing on the PC.
- Listing the paired phone in the drop-down.
- Connecting by itself after a restart, after sleep, and after walking out of range.
- Whether Windows reports "phone nearby" (if not, the retry timer still reconnects,
  at most 2 minutes late).
- What Windows answers when another receiver app already holds the phone. Tether shows
  the "close the other app" advice only when Windows says "denied".
- Why the sound sometimes stops after an automatic reconnect. The cause is not known.
  Disconnect and Connect did not bring it back; picking another device and then the
  phone again (on the PC) did.
- 0.9.2 mutes the phone's entry in the Windows mixer for one second and unmutes it
  when nothing is heard: after connecting, when the phone says it starts to play, and
  as the first step of Reconnect. Not tried on real Bluetooth: whether the entry is
  found, whether its meter shows the phone's sound, and whether this brings it back.
  No more than three such restarts in a row without sound.
- Reconnect (when the mute brought nothing) closes the link, opens another paired
  device for a moment and opens the phone again ten seconds after the press. On the
  main PC the person's own fix was that switch, very likely to a paired watch. Not
  tried: Tether doing it, and whether the switch or the time is what matters.
  Disconnect and then Connect does the same, so Connect then takes up to about ten
  seconds.
- Seen on the main PC with 0.9.3 (one evening, few samples): a silent link showed the
  phone's "A2DP SNK" source as unplugged and a working one as active; the mute did
  nothing for the dead link, a plain reconnect in 250 ms stayed dead, and sound
  followed both switches to the other device.
- 0.9.4 therefore reconnects by itself, without muting, when the phone says it is
  playing and the source is unplugged: once until sound is heard again. It needs the
  phone app 0.3.3 or later. Not known: what Windows shows while a working link's phone
  is paused, or plays to its own speaker or headphones (which might get that one
  reconnect). Android may pause the music when the link closes.
- If Tether is ended from Task Manager in that one second, the phone's entry stays
  muted in the volume mixer until it is unmuted there.

### Reading the log after silent sound

Press **Reconnect** while it is silent, with the phone playing, then read the lines:

| Line | Points to |
| --- | --- |
| `audio repair (...): sound after the restart` | the PC's side of the stream had stalled |
| `audio repair (...): still nothing after the restart` | not the stall, or the restart does not reach it |
| `audio repair (...): the phone is not in the Windows mixer` | Windows made no stream for the phone |
| `audio repair (...): the phone is muted or at zero on the PC` | the mixer's own setting |
| sound after `audio: switched to another paired device` | the switch released a stream that closing alone did not |
| `audio check (after the link closed): phone source active` | something else (another receiver app) holds the link open too |
| `audio check (Reconnect pressed): phone source unplugged` or `not present` | Windows says it is connected but the sound source is not there |
| `... phone source active, PC output silent` | the link looks right, but the phone is not sending, or not to this PC |
| `audio: the PC's sound output changed` shortly before the silence | the output switch |
| `audio: Windows says the link is closed`, `Windows answered the open with ...` | the link dropping and failing to reopen |

`phone source` is Windows' recording source for the phone (`A2DP SNK` in its name);
whether its state really follows the sound is itself untested.

## Pasting while another program reads the clipboard (0.7.1)

- Ctrl+V goes at least 250 ms after Tether's copy (150 in 0.7.1 and 0.8.0, which lost
  2 of 310 to a remote desktop's second read). The times come from one laptop: 137
  and 310 copies. `ci/paste-test/run.sh` repeats the pattern in the emulator; only a
  real PC shows the real rate. A program on another PC with other timing can still
  cost a paste.
- A program that opens the clipboard just as the target reads it, at any later time,
  still costs that paste. The keys are never sent twice, so the person presses again.
- "popup: shown, in front ..." and "popup: Enter reached the page ..." in the log are
  there to explain an Enter that does nothing. The laptop found one: the page heard a
  new press as a held key ("repeat: yes"), probably because it missed the last
  release. Such a press now pastes when let go. That is tried in the page tests only.

## Phone sound controls (PC half of 0.7.0)

- Never used with a real phone: that the buttons and slider do the right thing in the
  phone's players, and that the phone reports back.

## Volume mixer (PC half of 0.8.0)

- The rows, the waiting and the commands are tested with a pretend PC. The part that
  asks Windows for its sound sessions has only been compiled: Wine does not have the
  session list. `mixer-probe.exe` (`crates/tether-control/examples/`) checks it on a
  real Windows by playing silence and changing only its own volume.
- Never used with a real phone: how quickly a change shows, and whether the names
  match what Windows' own mixer shows.

## The PC's microphone

- The rules are tested with a pretend PC and plain values. No test mutes or sets a real
  microphone; `cargo test -p tether-control --test windows_read -- --ignored` only reads it.
- Muting and setting on a real PC, also with another microphone chosen for calls, and
  with one that has a mute button of its own.

## Held keys from the phone (0.8.0)

- The rules are tested with a pretend PC. `ci/keys-check.ps1` (with the input-probe
  example) passed all 10 checks on a real Windows PC with 0.8.0: held keys, no menu
  from Alt or Win let go alone, and release on silence and a lost connection.
- Ctrl+C with the Arabic layout and the keys from a real phone are untried.

## Memory on a real PC (open)

- Tether 0.6.0 on the main PC held 251 MB in 8 processes (tether 27 MB, 7 web view
  helpers), at 0% processor. Whether a window was open is not known.
- From the code: the popup's window lives as long as Tether, so its helpers always
  do. The settings window is destroyed when closed, and nothing else makes a window.
  On the test machine the count goes back from 8 to 7 after closing it.
- `ci/memory.ps1` names each process; run it on a real PC to see which helper is the
  extra one.

## Adding a device from a phone

The PC's half, the phone's half and both together were tested over loopback with two pretend
phones, and a drawn code was read again by the app's own decoder. Only real devices show:

- That the tablet's camera reads the code off the phone's screen: at arm's length, with the
  phone dimmed, and with a display that flickers or is folded.
- Android's own box for the fingerprint or PIN before the code, also with the PIN in place of
  the finger, and that the page comes up after it.
- That the page is black in screenshots, in recordings and in the recent apps list, and that the
  screen stays on for the two minutes.
- That the code ends when the phone is locked, when another app is opened and when the phone
  loses the Wi-Fi. The PC notices a lost Wi-Fi only after up to 20 seconds.
- A phone that is connected over Tailscale: the tile says that it works at home only, and the PC
  refuses. The refusal is tested by itself, without a real connection over Tailscale. A
  Tailscale subnet router at home makes a phone look like one at home: the PC cannot tell.
- The Phones page of the installed app with a device that was added this way, and removing both.
- A `phones.json` with `added_by` in it read by an installed older Tether. That it is ignored is
  tested with the older fields only. An older Tether drops it when it writes the list again.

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


## Phone controls at the tray, away from home, sending a file (0.10.0)

The page is tested in a browser with a stand-in, the placement and sync rules on
Linux. The window itself needs real Windows (Wine has no WebView2):

- Left click opens the controls beside the icon, second click, Esc and a click
  elsewhere close them; right click still shows the menu; from the hidden-icons box.
- Placement with scaling, a second screen and an auto-hiding taskbar.
- Opening the icon from the keyboard (Win+B, Enter).
- "Send a file": the Open box, and a real phone fetching the file.
- "Clipboard history" from the controls pasting into the program that was in front.
- A phone reaching the PC over Tailscale: the firewall rule, and Windows' profile
  for Tailscale's adapter. No Tailscale network is available to the tests.

## 0.10.1
- Following the window in front (`SetWinEventHook`) has only its rules tested. Not
  tried on real Windows: whether an administrator program's window is reported to it,
  virtual desktops, and pasting after Alt+Tab.
- The popup's background colour, against the white strip in its first frame.

The 0.10.1 build passed a check on real Windows (update from 0.9.4, pasting from the
popup by mouse and keyboard, first frame). Still not tried there:

- Copy-only after every window is minimised.
- The same paste with the icon on the taskbar itself, not in the hidden-icons box.
- A real click on the bare desktop before opening the popup (the check gave the
  desktop the focus another way).

## Touchpad, preview and notification (PC 0.11.0, phone 0.8.0 and 0.8.1)

The rules are tested alone and over the real link on one machine; the screens as pictures.
Only the real phone and PC show:

- Whether a smooth pointer feels better on mobile data, and whether 200 ms is right.
- Pinching at 24 dp a notch, and what programs do with Ctrl and the wheel. A thumb that rests
  on the touch area keeps two other fingers from pinching.
- Whether three fingers are caught within 300 ms, and that Samsung leaves them to the app.
- Android's edge gestures against the touch area, the handles of Arrange and full screen.
- The vibration when a row is lifted and changes places, and what TalkBack says there.
- The fading buttons of the full screen, and a text field under the phone's keyboard.
- The notification: that one Clear all, with sync idle, brings the second one at once; Hide on
  a locked phone; and over days, since One UI may treat a notice that comes back in its own way.
- The folded notification (0.8.1): Samsung's colours and room around the three icons, whether they
  are easy to hit beside the arrow that unfolds it, and that they go in time on a locked phone.
- Hide on the service's own notice (0.8.1): whether Android lets it go, or it asks to be swiped
  away; and that the swipe then hides it.
- Hide on the service's own notice on a locked phone (0.8.1): the line "Unlock, then swipe away to
  hide it", that it changes with the unlocking, and that the swipe then hides it.
- The notification in the signed, shrunk build (0.8.1): its folded view, icons and words are found
  by the system from outside the app; the tests use the build that is not shrunk.
- Sensitivity up to 400% (0.8.1): how it feels over two screens side by side, whether slow moves
  are still exact enough, and how easily the thumb sets one step (about 8 dp each). If Windows'
  "Enhance pointer precision" is on, it makes fast moves go farther still.
- The small picture from edge to edge (0.8.1) with real video, and whether a touch area of about
  100 dp under it is enough.
- A click while the smooth pointer still glides: the rest of the way goes as one step, which
  Windows' "Enhance pointer precision" may make longer than it was.

## Microphone, Black and the power button (PC 0.11.0, phone 0.8.0)

- Muting and setting a real microphone, two different default microphones (one for calls),
  a PC without one, and a program that sets its own level. A program set by hand to a third
  microphone still hears while the phone says "Mic muted".
- Black on a real AMOLED screen, and the start picture on a phone. On the PC a card on black
  is very faint (1.08:1), and names wrap in a narrow window.
- The PC app itself with a theme: a flash in the first frame, Windows changing between light
  and dark while the window is open, a bar that opens during a change, and a screen reader.
- Windows' own high contrast. The on/off switches do not show their state there; that is older.
- Shut down turning into Wake while a real PC goes off.

## Air mouse (phone 0.9.0)

The sums, the fingers, everything that stops it and the volume buttons are tested with a made-up
sensor. Only a real phone and PC show:

- How it feels: whether 30 degrees across the screen at 100% is right, whether the pointer rests
  when the hand does, and whether slow and quick turns go as far as one expects. The numbers are
  at the top of `AirPointer.kt`, those of the tap in `AirMouse.kt`.
- The real gyroscope: how much it drifts and how often it reports, a phone without Android's
  gravity sensor, and which way is up while lying down with the phone held overhead.
- The pointer at the moment of a tap: whether 60 ms are enough for the shake of the finger.
- The trembling of a real hand against `TREMBLE` in `AirPointer.kt`: too low and the pointer creeps
  while the hand rests, too high and slow aiming sticks.
- Which way is up when Hold begins far overhead, about 130 degrees and more, and with the phone
  rolled on its side and pointing more than about 65 degrees up.
- That the phone's screen stays as it is while the phone is rolled in the hand with auto-rotate on,
  comes back to that after the full preview and after another app, and turns again after the air
  mouse is switched off.
- The volume buttons on a Samsung: that no volume bar shows, and that both held at once do
  not do something of Android's own.
- A call that comes in, by the phone and by another app, and that the volume buttons then
  silence it.
- What TalkBack says at the circle, and that its Start and Stop are found.
- What an hour of it takes from the battery.
- That Toggle ends two minutes after the phone is put down: on the table a real sensor has to be
  quiet enough for no step at all.
- The screen's direction after Android ended the app behind another one, with the full preview or
  the air mouse open before.

## Keys while typing (phone 0.9.0)

The slide of the keyboard is played in the tests as Android's own calls. Only a real phone shows:

- Samsung's keyboard and Gboard, each with its own height, row of suggestions and speed: that the
  page changes once, at the start of the slide, and that nothing on it is under the keyboard.
- A floating keyboard and a split one: that the page stays and the bar says "Hide keyboard".
- The thin strip that some keyboards show beside a hardware keyboard, below 100 dp: the page stays.
- The slide with live video above the touch area: no stutter and no black picture. Also Android's
  Back gesture stopped half way.
- TalkBack: where it goes when the top bar and the button change places, and what it reads there.

## Gamepad, the PC's side (PC 0.13.0)

The link, who holds the controller and every way it is let go are tested with a pretend controller,
and what is said to the driver against its public headers. The real driver was only asked whether it
is there. `cargo run -p tether-control --example pad-probe -- --plug` plugs a real controller in for
about 25 seconds and prints most of these numbers; close games first. Only the real PC shows:

- That plugging in works without admin rights, how long it takes, and whether Windows plays its
  sound for a new device. The first time on a PC Windows sets the controller up, which may take
  longer than the five seconds Tether waits; the phone then says it failed, and a second try should
  work.
- How many of 125 reports a second the driver refuses, and how long one takes to reach a game.
- The rumble, there and back.
- That the controller is gone when Tether is ended from the Task Manager.
- Locking the PC while a game shakes the controller, and unlocking it: that the phone is still, and
  shakes again with the game's next word.
- The settings page while Tether really runs as administrator.
- Quitting Tether, or removing the phone, while the real controller is still being plugged in: that
  no controller stays behind, and that the next phone gets one.
- "The driver is off": nothing was switched off to see it. An old driver was not installed either.
- The delay from thumb to game at home and away, and how often the link stalls.
- That a game shows a pause when the controller goes, and not when a lost link comes back within
  ten seconds.
- Games whose anti-cheat refuses such a controller.

## Gamepad, the phone's side (phone 0.10.0)

The touches, the page and the thread behind it are tested without a phone, and from the finger to
the numbers the PC reads with the real core and a pretend PC on one machine. Only a real phone, with
a game on the real PC, shows:

- Ten fingers, both thumbs and both forefingers for a whole game: no button stays down.
- The delay from finger to game, and whether it holds over a long game with the PC's screen behind
  the buttons.
- Taps as short as a hand makes them, in a game at 60 pictures a second, also when Wi-Fi delivers
  several messages at once.
- Rumble in a game: how strong it is, and that it stops with the game, the page and a lost link.
- Aim by turning in a game, lying either way round, and turning the phone over meanwhile. It begins
  at 24 % of the stick, which may jump in a game with a small dead zone.
- The PC's screen behind the buttons: that the controller is not slower with it, and that the picture
  comes back after another app and after the Wi-Fi was gone.
- Home swipe, notifications, a call and the lock while a button is held.
- The camera hole on either side; the bars and the screen's direction after leaving; a tablet and
  split screen.
- TalkBack: every button by name, and leaving by a double tap.
- That the screen goes off 10 minutes after the last touch.
- Another phone wanting the controller, the driver missing, off and too old, and Tether started as
  administrator, each with its sentence on the page.

## Zoom of the small preview (phone 0.12.0)

The fingers, the arithmetic, the label and what reaches the PC are tested, and the pictures show a
drawing in place of the video. That Android only places and scales the video's surface, and neither
makes it anew nor gives it other buffers, is read from its source for Android 12 and 16; the tests
see that the view keeps its size. Only a real phone shows:

- Real video while two fingers zoom and one moves: no black picture, no flicker, and no restart.
- That the enlarged video stays inside the preview and never lies over the buttons or the touch
  area, also during the slide of the keyboard. On Android 12 to 14, and later where the phone leaves
  that switched off, its surface is not cut: it reaches further under the page, and only the hole in
  the page keeps the rest out of sight.
- That the video and the arrow move together, and whether an edge of the preview shows a thin line.
- How it feels: whether 5 times is enough, whether 720p is still readable then, and whether the
  view follows the pointer too early or too late at 12 % from the edge.
- The label: whether it is in the way in the corner, and easy to hit.
- What it costs in battery, and whether the phone still hands the enlarged video to its screen
  without drawing it itself.
- TalkBack: that it finds the label and says what it does. Its own gestures take two fingers, so
  with it on the preview may not be pinched.

## Administrator windows from the phone (PC 0.16.0, and the shield on the phone)

The messages, the pipe, both checks of who is at its ends, the letting go when either side ends, the
switch, and that Claude's tools reach none of it are tested, also between two real processes. In those
tests the helper has ordinary rights and presses nothing. It was never started with administrator
rights, so only a real try on Windows shows:

- That the helper starts at all: whether Windows names Tether as its parent after "runas", as the
  helper insists on. If not, the switch says that the helper could not start.
- Mouse, wheel, keys, held keys, text and the touchpad's drag in Task Manager, the registry editor
  and an administrator's terminal. "Full screen, Touch" there: Microsoft says that `SendInput` reaches
  programs of the same or a lower level, and does not say it about synthetic touch.
- That a finger lands where it should on a second screen and with another scale.
- That ordinary windows, the Start menu, the on-screen keyboard and games go on as before with the
  switch on.
- That the sentence "Windows doesn't allow this on administrator windows" is gone with the switch on,
  is there without it, and still shows for Windows' own question and the lock screen.
- Windows' question on a PC that asks: yes, no, and leaving it open while the switch is turned off.
- A PC whose person is no administrator, and one with "Administrator protection": there the helper
  runs as somebody else and is turned away; the switch then says that it could not start.
- After a restart of the PC: that it is on again without a question where Windows never asks, and
  "Off since the restart" where it does.
- Ending Tether, the helper or both in Task Manager while a button and a key are held.
- An update of Tether while the switch is on. Seen on a real PC with 0.18.0 and both helpers on: the
  first 0.19.0 installer gave up, as it may not end the helper. After the ordinary `tether.exe` was ended
  the helper went by itself within seconds, the installer ran through, and "phones reach administrator
  windows" came back with the new version without a question. The installer now does these steps itself.
  Tried with two stand-ins, one of which refuses to be ended: silent, passive and with the window,
  updating and uninstalling. Not tried: this installer with the real helpers.
- Whether an antivirus or a game's anti-cheat minds the helper.
- The delay for a hand. Measured is the way to a helper with ordinary rights and back.
- On the phone: whether the shield is easy to see, and TalkBack on it.

## The processor's temperature (PC, after 0.16.0)

The numbers behind the temperature, the pipe and both checks of who is at its ends, the switch, when
the reader starts and ends, the order of the installing, and that no phone and none of Claude's tools
reach any of it are tested, with a pretend driver, a pretend installer and pretend servers. The reader
had ordinary rights in those tests. The real driver was never loaded, opened, installed or removed by
them, and nothing was downloaded. Only a real try on Windows shows:

- That the reader starts with administrator rights and takes the driver's library, that the driver takes
  the module that Tether brings, and that the temperature is the one other monitors show (Tctl/Tdie).
- The offsets of the first Ryzens and Threadrippers (1600X, 1700X, 1800X, 2700X, 19xx, 29xx). They are
  from public sources; none of these processors was tried.
- Another monitor, such as LibreHardwareMonitor or HWiNFO, at the same time: that both go on giving
  sound values.
- That the reader is gone from Task Manager about half a minute after Stats is closed on the phone, and
  comes back within a few seconds.
- A PC where Windows asks: yes, no, and that it does not ask again until the switch is pressed.
- The real cost of one reading, and whether sleep and waking the PC leave the driver usable.
- The whole installing on a PC without PawnIO: the download from GitHub, Windows' question, that the
  installer runs from the folder nobody can write to, its exit code, and that the driver is found then.
- "A half-removed copy is in the way" with a real half-removed copy.
- That the driver is there again after a restart of the PC.
- Whether an antivirus or a game's anti-cheat minds the driver, the reader or the download.
- That `Third-party-notices.txt` lies beside `tether.exe` after an installation, and goes with it.

## Wake through another computer (phone, after 0.12.0)

The phone's half talks to a pretend laptop on this machine. The exact bytes it sends were given once to
the server code of "Tether Wake", which took them, and its answers are what the tests read. No real
laptop, Tailscale or phone was used. Only those show:

- A press on mobile data with Tailscale on: that the laptop is reached and the PC wakes, from the app
  and from both kinds of widget, also with Tether closed.
- That Android gives Tailscale as the network in use, with its 100.x address, also when Tailscale is set
  to leave the rest of the phone's traffic alone. Tether sends nothing to the laptop without that.
- The laptop's Tailscale name in place of its address (Tailscale's own names have to be on).
- Another Wi-Fi than the home one, and one that uses the same numbers as home (192.168.1.x is common).
  The phone takes that one for home and sends the packet there. In the app the laptop is then asked
  after all, 8 s later, if the PC is still silent. The widget does not do that, because its time is too
  short: there it says "Wake sent" and the PC stays asleep. Open the app and press Wake instead.
- Android 17's local network permission. By Android's source, Tailscale's addresses count as local even
  through a VPN, so without the permission nothing would get through. Tether asks for it first, as it
  does for the PC; how a real phone behaves was not seen.
- Tailscale waking up slowly after the phone slept: the widget waits 7 s in all, the app up to 10 s.
- TalkBack reading what came of Save.

## The sharing bar and the preview on a tablet (after PC 0.15.0 and phone 0.12.0)

The bar ran several hundred times with real windows on a Windows desktop nobody sees
(`cargo run -p tether --example bar-stress`), with a pretend capture. The decoder's second chances
run against pretend decoders, and the tablet's pages at 1752 x 2800 in both directions without a
real video surface. Only the real PC and tablet show:

- Which of it the tablet's fault was. After a try: `adb logcat -s TetherScreen` names the decoder, the
  size, the error, and how long the first picture took. The PC's log has one line when a viewing begins
  and one when it ends, with the place of the device in the list, the size, the number of pictures and
  why it ended.
- That the tablet's decoder starts and draws at 540, 720, 1080 and 1440 lines, small and in full screen.
- Whether a decoder holds pictures back until more come: on a still PC screen few do. After 8 seconds
  without one the app starts over by itself.
- Android's own decoder in software at 1440 lines and 60 pictures a second: it may be too slow for that.
- The words "The PC sends its screen, but it can't be shown here" on a device where it is so.
- The tablet lying down: the picture above, the touch area and the rows side by side below it. How that
  feels, also with the keyboard up, in split screen, in DeX, and with a keyboard cover.
- Full screen on a tablet held upright: Android does not let an app turn a large screen, so the picture
  has black above and below it.
- The bar on another virtual desktop of Windows: Tether counts it as visible there. Pictures go on.

## The new Stats page (phone, tablet, and the page "Stats" on the PC)

The history, the limits for hot, every layout and both pages ran against pretend PCs and a clock of the
tests' own. The page on the PC ran in Chromium, not in Tether's own window. Only real devices show:

- The settings window itself: open Stats, minimize it, wait, bring it back. The lines must have a gap for
  that time, and "Live" must come back within about a second. The same after Win+D and after a lock.
  Windows does not tell Tether when another window merely covers it: the readings go on then.
- That the page and a phone watch at the same time, both "Live": they share one reading.
- With the processor's temperature on: that the reader starts when the page is opened, and is gone from
  Task Manager about half a minute after the page is left or the window is minimized. With it off:
  "Temperature not available", and nothing starts.
- What the page costs on the PC, with an old graphics card too, and what an hour of Stats costs the phone's
  battery. Nothing moves between two readings.
- Real pace: over Tailscale a reading can take longer than on the home network. Up to 5 seconds between
  two are joined, more is a gap.
- "Hot" (processor from 85, graphics from 83) and "Very hot" (95 and 92) with a real load: whether it
  comes too often on this PC.
- The tablet in split screen and while it is turned: the minute has to stay, the columns change.
- TalkBack on the phone and Narrator on the PC reading a card: its name, the percentage, and for the graph
  only the most of the last minute.

## The song that plays, with its picture (after PC 0.16.0 and phone 0.12.0)

Both ways ran on the real link with pretend players on the PC and on the phone. Windows' own picture
decoder was tried with made pictures, the phone's row and its service only in Android's test copies.
No real player was listened to, played or paused. To see what this PC would tell a phone, without
touching anything: `cargo run -p tether-control --example song-probe -- 30`. It writes the names to
that window only. Only a real PC and phone show:

- Which players tell Windows what they play, whether their pictures come through, and how soon after a
  change. Some send the title first and the picture a moment later.
- Whether each player's place in the song is right: a few say where they are only now and then. A jump
  of more than 1.5 seconds is told, a smaller one is not.
- A browser with several tabs: Tether shows the one that Windows calls the current one, the same that
  the media keys go to.
- That Android lets Tether read the song after "Notification access" is given, on a phone where Tether
  did not come from a store: Android 13 and later may first say "Restricted setting".
- That it goes on after the service has let go of Android at once, after a restart of the phone and
  after an update of Tether. By Android's source the permission is enough. If it is not, the song stays
  away from the PC, and nothing else changes.
- That Android calls Tether when the permission is taken away while a song plays. If it did not, the PC
  would forget the song at the next change of the sound.
- What Android's page says of Tether: every kind of notification should be off there and not to be
  turned on.
- Phone players that hand over only the address of a picture, not the picture: then the PC shows none.
- How the small window looks and feels over a real picture, and TalkBack and Narrator reading the time.
- How much battery it takes on the phone while the PC is on: per change of the song one small picture is
  made (some 10 ms), and nothing in between.

## Edit Home (phone, after 0.12.0)

Moving, resizing, removing and putting back ran under a pretend finger, a pretend keyboard and the actions
a screen reader calls, at the sizes of a phone and a tablet. Only a real device shows:

- How dragging feels: holding a box, the short buzz when it is lifted and at every new place, the page moving
  along at its upper and lower edge, and whether it stays smooth on the phone and on the tablet.
- Holding a box's title or empty part on Home: that it is found, and that nobody opens Edit Home by accident
  while scrolling or while resting a finger.
- The red minus at the left edge of the screen, beside Android's own back gesture.
- TalkBack: reading a box, its actions (move up, move down, make small or wide, remove), and where it goes on
  after a box was removed.
- A real keyboard: Tab from box to box, the arrows and Delete.
- Turning the device, split screen and DeX while editing: below 640 dp Home is one column, from there two, each
  with an arrangement of its own.

## Large text on Home, and names in the PC's windows (after PC 0.17.0 and phone 0.14.0)

Every box of Home and Edit Home was laid out 360 dp wide, small and wide, at 100 to 200 % text, and its
lines were read back: no word is broken in two. Only a real device shows:

- The same in Samsung's own letters, if another font is chosen in Android's settings: some are wider.
- Names that the person or Windows gives, such as an output's, still end in dots where they are too long.
- The name on the PC's popup with a real phone and a real tablet connected, one after the other and both.

## Stop Tether in the background (phone, after 0.14.0)

Settings, right under "Sync with PC". Tested without a device: after Stop the service, its notice and its loops
are gone, nothing starts at boot, after an update or from a tile, widget or share, and every switch is as it
was after "Turn on again". Only a real device shows:

- That the PC sees the phone leave within a few seconds of Stop, and that no connection of Tether is left.
  Hanging up wakes a waiting read on Android but not on Windows, where the tests run.
- A restart of the phone, and an update of the app, while it is stopped: no notice and nothing in "Active apps".
- What the battery page says of Tether after a day stopped, against a day with sync on.
- Samsung's own limits ("Sleeping apps", "Deep sleeping apps"): whether sync comes back by itself after "Turn
  on again" when the phone has put Tether to sleep meanwhile.
- The tiles of Quick Settings that were already open when it was stopped: "Stopped" shows at the next opening.

## The PC's downloads, the PC's side (after PC 0.17.0)

The part that asks Gopeed Custom ran against a pretend one, and the real pipe calls against a server
inside the test, with a pipe name of its own. The Gopeed Custom of this PC was never asked, started or
stopped. Only a real PC shows:

- That Tether finds Gopeed Custom where it lies, tells it from the ordinary Gopeed, and shows the right
  path before the switch is turned on. It has no installer: Tether looks at what it starts with Windows,
  at its link type, in the usual folders, and at a running gopeed.exe.
- That the real one lets Tether in and understands every question: list, pages, pause, go on, delete,
  unpack, links, magnets, torrents, "when all finish".
- A torrent with more than 100 files, of which some are picked: that just these come. Tether tells the
  phone their places and asks Gopeed Custom by its own numbers, page by page; tried with pretend ones.
- Phone and tablet at once, with Downloads open on both: Gopeed Custom has room for three connections, and
  Tether never holds more.
- "Start it" from the phone: that it comes up without a window, and how long it takes until its pipe is
  open (Tether waits 30 seconds).
- That a download begun at the PC is noticed while a phone only waits for "finished": Tether goes by how
  much the process writes. If the real one writes a lot while nothing downloads, it is asked every 15
  seconds, which costs a little and changes nothing else.
- What it costs both programs, by the Task Manager, with a page open and with a phone only waiting.
- Narrator reading the switch and the line below it.

## Downloads of the PC (phone, after 0.14.0)

The box on Home, the page, its sheets, Add download, sharing and the notice ran in tests against made-up
answers, and the calls themselves once against the pretend PC. Only real devices show:

- The whole of it with Gopeed Custom on the PC: that a link, a magnet and a `.torrent` really arrive, and how
  long a magnet takes.
- Sharing from a real browser and from a file manager: which kind of file they say a `.torrent` is, and that
  Tether is offered. One that is opened (not shared) under another type than `application/x-bittorrent` is
  not offered to Tether.
- That Tether appears among the apps for `magnet:` links, beside a torrent app on the phone.
- The windows over another app: how the question looks over the browser, and the keyboard over the field. Pressing
  Home ends a shared look, a screen that goes dark does not (for two minutes, as long as the PC remembers it).
  That a tap does not count while another app draws over the question.
- Leaving Tether to copy the password of an archive, and coming back to the same sheet.
- "Remove from the list" of an unfinished one: that the real Gopeed Custom says it can (only a new build does;
  with an older one the phone offers "Cancel download" alone), that what has arrived really stays on the PC, and
  that "Delete the file too" puts it into the Recycle Bin. What stays may have its final name and size and look
  finished.
- Files that could not be added ("2 of 5 could not be added"): no pretend PC says that.
- The notice "A download has finished": with the screen off, on Wi-Fi and away from home, and that a tap opens
  the page. On mobile data it waits until the screen is on, as "Find my phone" does.
- After Android ended Tether, what finished meanwhile is not told: the phone starts counting anew.
- TalkBack on the page and its sheets, and a torrent of very many files.
- How much battery the page and the box take while something downloads.

## The phone as the PC's camera (after PC 0.18.0 and phone 0.15.0)

The messages are in `docs/camera.md`, what the PC's pages get in `docs/camera-page.md`. All of it ran
inside test programs: a pretend phone on one end, the camera part's own code on the other, and between them
Tether's real connection, pipe and second process. **Nothing was ever registered in Windows, and no app has
seen this camera yet.** What that did not show:

- Putting the camera part in place and taking it away with administrator rights, and what Windows asks.
- That apps list "Tether phone camera" and take it: Windows' Camera app, Discord, Teams, Zoom, a browser, OBS;
  which size each takes, and that older ones without NV12 get a picture.
- Windows' camera service as the one who loads the part: its rights to the file and to the pipe, and that it
  lets the part go when no app uses it.
- A PC without Microsoft's Visual C++ runtime: the camera part no longer asks for it, read from the file.
- Making the camera anew after another quality was chosen, while an app is open that listed it before.
- Windows' own switches: Settings > Privacy > Camera, and whether the camera comes back by itself after it.
- Any real camera, and a phone's encoder: the video of the tests is made by Windows' encoder.
- Real Wi-Fi: how many pictures arrive, the delay, and a change of network in the middle.
- 4K from a phone, and for an hour: heat on the phone, and how busy the graphics card is.
- Sleep: an app that had the camera open when the PC went to sleep, and after it woke.
- The uninstaller's question, and the checks for the camera part in `ci/build-pc.sh`, which need its tools.
- That a phone over Tailscale is refused: the decision is a unit test, no such connection was made.
- Two real devices, one of which is chosen while the other is the camera.
- **On by hand and recording with a real phone.** The pretend phone sends video of Windows' own encoder, and Windows'
  own player plays the file, also one cut off at any of its boxes. Not seen: a real phone's encoder in the file, whether it
  says the same after another lens was chosen (else each change makes another file), a film of an hour (one of made-up
  pictures ran in fast motion), other players and editors, and a phone turned while it records.
- **The sound of a recording with real microphones.** No test opens one. A beep and a flash made by the tests lie within a
  millisecond of each other for both sources, as Windows' own player reads the file, but two numbers in
  `tether-control/src/camera/sound.rs` are estimates: `PICTURE_LATE` (100 ms, a picture's shortest way, for the PC's
  microphone) and `PHONE_LATE` (2048 samples, the phone's encoder). Clap before the camera, once for each source, and
  put in what is seen. Later than 40 ms is to be noticed.
- The PC's microphone: that the name below "PC's microphone" is the one Windows shows, that Windows gives it while another program uses it, in a real call too; a Bluetooth one; pulled
  out and put in again; Windows' switch for it turned off; whether this Windows asks the person when it is opened the
  first time; and a Windows without Media Foundation (the "N" editions), which must say that it gives no sound. The
  failures are tried with a pretend one.
- An hour with sound of real clocks: an hour of made-up times, 100 millionths apart, stayed within 8 ms in fast motion.
- A recording while the PC goes to sleep or Windows shuts down: that Windows gives it the time to end its file, and that
  the PC stays awake by itself meanwhile. A disk that is really full, and one with FAT. A power cut.
- "Choose a folder", "Open folder" and "Show in folder": Windows' own windows, opened by no test.
- **60 pictures a second in a real app.** That apps see the sizes with 60 and take them, which of them take 30
  all the same, and that Windows' camera service passes 60 on. The list, the pipe, the decoding and the
  camera part's own code ran at 60 inside a test program.
- **The update of the camera part from version 1 to 2 with administrator rights** ("Update"). The commands ran
  in a test folder and a test key. Not seen: whether Windows' camera service takes the new file at once, or only
  after it has let go of the old one (then the camera may offer 30 until no app has used it for a
  while, or until a restart), and an app that has the camera open meanwhile.
- 60 from a phone over real Wi-Fi: how many arrive, the heat, and what an app with 30 gets beside one with 60.

### The phone app

Its rules, its one waiting connection, the service, the notices and the screens ran with a pretend camera,
a pretend encoder and a pretend PC; the calls themselves over real sockets on this machine. **No camera has
been opened by this code.** Only a real phone and tablet show:

- That the camera and the encoder start at all, for every lens and size the app lists, and that the list is
  true: which lenses Android gives, their zoom, and 30 pictures a second in each size. Above all the lenses
  behind another camera (`0.2`), which Android may name and still refuse.
- That the picture is upright, held in every direction and while it is turned, front and back, and on a tablet
  whose sensors lie the other way. That writing held up to the front camera can be read.
- The camera while the phone is locked and dark, also after hours of sleep: that the service keeps the right to
  it. After Tether was swiped away, after Android ended it, after a restart, after an update of the app, with
  and without "Appear on top".
- Samsung's own battery rules: whether the service lives through a night.
- Android's green dot, and that it goes within a second after the app on the PC lets go.
- Another camera app in between, and a phone call with video: that the PC's picture stops and comes back.
- The notices as the phone draws them, on the lock screen too; Stop and Flip there without unlocking.
- "Light up the screen" on a dark phone, with and without "Appear on top", and that it goes dark again by
  itself; "Vibrate", and that the tablet has no such row if it cannot.
- Ask first: the tap on a locked phone starts the camera without unlocking it.
- Each of "Frames per second" with each lens: that 15, 24 and 30 really arrive at that rate, also in a dim room,
  that Auto goes down there and the picture is brighter for it, and how long the picture stands still when it is
  changed. What a video at 15 and 24 looks like in Discord and the like. That the phone lists 15, 24 and 30 and
  the tablet 15 and 30: taken from what Android says of them, not from these lists.
- 60 in Tether itself. A trial app got 59.6 a second from the phone's main camera for two minutes, at 720 and 1080.
  Not known: the wide ("2") and the front ("1") camera, which had 40 to 44 in only 1.2 s with the start in it, and
  2x ("0+"). If one of them is too slow: that the video goes on at 30 after about five seconds, and that the 60 goes
  away on the PC. That a warm phone does not lose its 60 for good.
- Delay, heat and battery in half an hour of video in each size, and one size less when it gets warm.
- Wi-Fi gone for two seconds and for a minute, and a Wi-Fi that Android calls metered: there the phone does
  not wait for the camera.
- The microphone for recordings. It ran with a pretend microphone and a pretend encoder only; **this code has heard
  nothing yet**. Only a device shows:
  - that `AudioRecord` and the AAC encoder start, and how it sounds;
  - **sound against picture, with a clap**: the aim is under 40 ms. Known beforehand: the encoder lays the sound 21 to
    43 ms late, which the PC takes off. Once with the whole picture and once moved to the side, since Tether then cuts
    it and the time comes another way. Once more after the phone has slept for hours: a camera may count those, the
    sound does not (`Stamps` looks which it is);
  - the microphone for the service while the phone is locked and dark, after a restart (it needs the same tap as the
    camera), and when the permission came later: switched on while a recording runs already, then Tether left;
  - the permission taken away in Android's settings while it records (Android may end Tether for it), and Android's own
    switch for all microphones in the quick settings;
  - a phone call, a voice message and another recorder in between: that the PC is told, that the video goes on, and
    that the sound comes back by itself;
  - Android's question, a first and a second "Don't allow", and that "Open settings" leads to the right page;
  - Android's green dot, and that it says only "camera" again within a second after the recording; "Camera and
    microphone are on" in the notice.
- Phone and tablet both switched on: that only the chosen one is asked, that "Use this phone" changes it while
  an app uses the camera, and how long the picture is gone then.
- Another lens, size or side while an app uses the camera: how long the picture stands still. Each time the
  camera is opened anew. And 4K: whether the phone's Wi-Fi and its heat allow it for more than a minute.
- Zoom: that each lens goes as far as the list says and stays the same lens all the way. The main camera is
  often several in one, and its picture is cut instead of zoomed to keep Android on the one lens; some phones
  may still go over to another, also close up or in the dark.
- Moving while zoomed in: that the picture goes the way it is pulled, up to all four edges and no further, on
  the front and the back camera and with the phone held in every direction.
- **Photos.** The rules, the sessions' order, every refusal and the way to the PC ran with a pretend camera; the cutting
  with a made-up picture. **No real camera has taken a photo.** The app "Photo test" (`docs/camera.md`, "The photo's
  trial") finds out, on the S23 Ultra and the Tab S8+:
  - how large the photos are, for each lens, also one behind another, and whether that comes from the lens that is meant;
  - which way works beside 1080 at 60, 4K and cutting, and how long the video stands still: about a second is expected;
  - that the video is back after each photo, at 60 too, and the lens does not lose its 60 or its moving;
  - that the photo is upright however the phone is held, front and back, the cut one too, and shows the same part as the
    video with more above and below.
  - Only with Tether and a PC: that a photo in a dark room is not worse for the short wait for light, and that the video stays
    smooth while the photo is sent over Wi-Fi.
- The time of each picture goes to the PC while it wants it: that it is steady on a real encoder, also over a lens change.
- Moving on a camera that zooms only into the middle, as all of the S23 Ultra and the Tab S8+: there Tether cuts the
  part out with OpenGL. When it does so, the arithmetic, the life of the drawing and a drag on a pretend PC are
  tested; **not one picture was drawn**, as the tests have no OpenGL. Only a real device shows:
  - that it draws at all, upright and not mirrored, in the same colours and brightness as the camera alone;
  - how long the picture stands still at the first move and a second after "To the middle", and that it does not
    jump, also not the colours; that no still picture is left when it is dragged back and forth;
  - how sharp it is against the camera alone at 2x, 3x and 8x, above all with the 3x and 10x lens of the phone (cut
    from 1440 lines) and the tablet's lenses that give only 1080;
  - heat and battery in half an hour of it against half an hour in the middle: the camera gives 4K all the time;
  - at 60 a second: that it stays at 60 once it is moved, what OpenGL costs then, and how soft it is from 1080 lines;
  - another app or face unlock that takes the camera meanwhile, another lens and quality, and a dark screen;
  - that `dumpsys activity service` has no "middle only" in its record.
- The lenses behind another camera (`0.2`): zoomed only where Android says their picture can be cut, else the
  list says they cannot zoom. Whether a phone that says so does it.
- The lens `auto`: whether the phone and the tablet offer it at all, that the picture goes over from wide to
  long while it zooms, and how much it jumps there.
- Twenty changes a second while the person drags: that the video stays smooth and how far it lags behind.
- "Stop Tether in the background" while an app uses the camera: that the green dot goes at once, and that the
  camera is ready again after "Turn on again".

## The camera on the PC's pages (Settings, Camera; the popup near the clock)

Only in a browser with the app part faked (`app/ui-test/camera.js`), among it with what the app's own code
says in every state (`camera-answers.json`). What that did not show:

- The real app behind it, Windows' question, and a real picture: how late it is, and how moving and
  zooming feel when the phone answers over Wi-Fi.
- The popup as a real window: its height when the camera's view opens and closes, and that the
  preview goes on after the window has slept.
- The preview as often as the video comes, up to 60 a second: how smooth it looks in the real popup, and what
  WebView2 takes for it. The number on the picture beside what the phone really sends, and what a screen reader
  says of it.
- Windows' own text size and its high contrast, a real screen reader, touch.
- By hand, photo and recording: the pages were tried with a pretend app only. With the real one: how long "Turn on
  camera" takes, the small picture, "Show in folder", Windows' window for choosing a folder and what is in front then.
- The red dot on the icon near the clock in its real size, on a light and a dark taskbar, and its words while the
  pointer stays on it (they are written anew each second).

## The folder for files from the PC (phone, after 0.16.0)

Tested with a pretend storage provider over real files. Only a real phone or tablet shows:

- Android's folder chooser on Samsung: that it opens, starts in the folder chosen before, lists the SD card (and
  a USB stick), and refuses Download itself and the top of a storage.
- That the permission is still there after a restart of the phone and after an update of Tether.
- An SD card: how it is called, taking it out while a file is being saved and at other times, a full card,
  and files over 4 GB on a card formatted as FAT32. Each should end in Download/Tether.
- That another app opens a file from a chosen folder, and that a copied one can be pasted.
- "Show in folder" for a chosen folder: that My Files starts in it, also on the SD card. Android's Files app is
  the second try, and for a folder that is neither on the phone nor on a card nothing may open.
- Saving straight into Download, beside what other apps put there, and a second file of the same name.
- How long a big file takes into a chosen folder, which goes through one more layer of Android than Download.
- That the system tells an app at once that its permission was taken back: a file there then reads as "cannot be
  reached". In the tests the permission is missing, but the pretend storage would still have given the file.

## Files on a connection of their own (after PC 0.19.0 and phone 0.16.0)

The speeds in `sync-protocol.md` come from one PC with a made-up line in between. What that cannot show:

- Real Wi-Fi: how fast it is in the same room and two walls away, on 5 and 6 GHz, and over Tailscale. Each
  finished transfer leaves one line in the log of the PC and in the phone's (`adb logcat -s TetherFiles`): size,
  seconds, MB/s, and how long it waited for the network, for its own storage and for the other side's.
- Lost packets: the numbers for them are worked out by a formula, not measured.
- The phone's processor and storage: a phone may write or decrypt more slowly than the network brings it.
- The touchpad, the preview, the sound and a game while a big file goes: files give way then, which is tried
  only with a made-up line.
- The screen off for the whole of a big file: whether Wi-Fi's saving of power slows it down or ends it.
- Going out of the Wi-Fi and back, or over to Tailscale, in the middle of a file.
- Warmth and battery during some GB.
## Black screens (after PC 0.19.0 and phone 0.16.1)

A black window lies on every monitor, above the others. What can be seen all the same, by design:

- The pointer. Windows can hide it for everybody, but nowhere says that it brings it back when the program that
  hid it dies, so Tether leaves it alone.
- What Windows draws above every program: the Start menu, search, notifications, the volume display, Alt+Tab,
  the touch keyboard. Also the lock screen, the question about administrator rights, and games in exclusive
  full screen. A new monitor, or a window that puts itself on top, shows for a moment before it is covered.
- The monitors stay lit: in a dark room black still glows, except on OLED.
- While a program with administrator rights has the keyboard, Windows does not let Tether hear the Esc at the PC.
  The phone's button works, and so does locking the PC (Win+L).

The tests made the windows only on a desktop that is never shown: that they cover each monitor, are marked to be
left out of pictures, come above a window that was put above them, go at sleep, lock, sign-out and closing, and
are gone when the process is killed. **No real monitor was black.** Only the real PC shows:

- That every monitor is black to its edges, also with HDR, at different scales, and above the taskbar.
- **That the phone's preview goes on** in all its three ways, and smoothly: with the windows left out, and with
  programs that stop drawing when they believe they are covered (browsers, video).
  `black-trial.exe --black` (`cargo build -p tether-control --example black-trial`) makes the monitors black for
  8 seconds and tells how bright each of the three ways saw the main one before and meanwhile. Only with the yes of
  whoever sits there.
- That clicks, the wheel, touches and keys from the phone reach the programs below, and that Esc from the phone
  goes to them and not to Tether.
- The Esc key itself: the rule for it is tested, a real key was never pressed. It is kept from the program below.
- Sleep, lock, sign-out, a monitor plugged in and switched off, and "Match phone" while black: each was only a
  message sent to the windows.
- On phone and tablet: that the button follows within three seconds when the PC shows its screens by itself.
