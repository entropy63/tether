# Black theme, one power button, the microphone, and a steady Output tile

26 December 2026. Drawn and approved. Part of PC 0.11.0 and phone 0.8.0.

## 1. Black theme, on the phone and the PC

- A fourth choice beside today's: **System, Dark, Black, Light**, in this order. Today's Dark and Light stay as they are. System looks as it does today, also at night. The first choice after an update is what it was before (the PC: System).
- Black is Dark with these colours, everything else the same: window `#000000`, card `#0B0D18`, raise `#151626`, line `#242542`, selected `#1F1D46`, behind a warning `#2A2208`, behind danger `#2B141E`.
- The phone and the PC each keep their own choice.
- **Phone:** in Settings where the theme is chosen now. Also the ring screen and Android's own bars. Widgets and notifications stay as they are.
- **PC:** a row "Theme" at the top of General with the small text "System follows Windows." It works at once in every open window of Tether: settings, the clipboard panel with the phone's controls in it, and the bar shown while the screen is shared. No flash of another colour when a window opens. Windows' own menu by the clock stays as Windows draws it. A settings file with a theme this version does not know counts as System and loses nothing else.

## 2. Shut down and Wake in one button

- Power has four buttons: the first one, then Sleep, Restart, Lock. "Wake" and "Shut down" are no longer there twice.
- PC on (connected): the first is **Shut down**, in the danger colour. It asks first, as today.
- Otherwise it is **Wake**: filled when the PC cannot be reached, quiet with a dashed edge while connecting, faded and dead where waking cannot work. All as today's Wake.
- A question that is open when the connection goes behaves as today's.
- The home-screen widgets and quick tiles stay as they are: what they know may be old.

## 3. The PC's microphone

- **What it is:** Windows' default microphone, and the default one for calls when that is another. Both are muted and set together. "Muted" is shown only when all of them are muted, so the phone never says muted while one still hears. The level shown is that of the default one.
- **Between the two:** `State.mic: Option<Mic>` with `Mic { volume: u8, muted: bool }`, in JSON `"mic":{"volume":70,"muted":false}` or `null`; `Command::SetMicVolume { percent: u8 }` (`set_mic_volume`, 0 to 100) and `Command::SetMicMuted { muted: bool }` (`set_mic_muted`). An older PC sends no `mic`; the phone then shows nothing and never sends the two commands. A PC without a microphone sends `null`; a command then is refused as unavailable.
- Tether only changes the microphone's mute and level. It never listens, and it never logs the microphone's name.
- **Home:** under the play buttons in Sound, over the whole width: "Mic on", or "Mic muted" in the danger colours with an edge. A tap changes it. There only if the PC has told of a microphone.
- **Behind "Apps ›":** at the top, above a line and the apps: "Microphone", under it "On · 70%" or "Muted · 70%", a mute button and a slider, like an app's row.

## 4. The Output tile keeps its height

- At most two rows, whatever the number of outputs: the one in use and the one used before it. Without an earlier one, the first other on the PC's list. The two stand in the order of the PC's list, so that a tapped row does not move.
- A name takes one line and ends in "…"; a screen reader says all of it.
- With more than two outputs the title has "All ›". It opens the sheet "Sound output" with the PC's name and every output, whole names, the one in use with a tick. A tap chooses and closes it.
- With one or two there is no "All ›". The phone remembers the one used before, for each PC.
- An output whose name has "TV" as a word gets the screen picture.

## 5. Tests

Rules alone; the screens as pictures in Dark, Black and Light and with large text; the two new commands from the phone's core to a pretend PC; old with new both ways. Real microphones, and how black looks on the real screens, only the owner's devices show.
