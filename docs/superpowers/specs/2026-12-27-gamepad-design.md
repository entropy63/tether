# Gamepad: the phone as a controller for the PC's games

PC 0.13.0, phone 0.10.0 (versionCode 21). The drawing (board, behind, themes) was approved as drawn on 27 December 2026. In texts the PC is called by its own name; here it is `My-PC`.

## 1. What it is
- The PC sees one Xbox 360 controller, through the driver ViGEmBus (installed by the person, never by Tether). It is plugged in only while the gamepad page is open on the phone.
- Not in use it costs nothing: no thread, no handle, no memory, no question to the driver, no sensor.
- Same right as mouse and keyboard, which is missing only while Tether runs as administrator. One phone, one controller at a time.
- Later, not now: moving single buttons, several layouts, a PlayStation controller, two phones.

## 2. Way in
Last row of Home: "Open an app" and "Gamepad" side by side, two tiles of the same height; with large text they may stand one below the other. "Gamepad" is there only when the PC's state says `gamepad`; without it "Open an app" keeps the full row as in 0.9.0.

## 3. The page
Landscape (either way round), full screen, bars hidden, no bottom bar. The screen stays on; after 10 minutes without a touch it may go off by itself. Measures in dp for a page of 824 x 384, medium size, origin top left; right x = 824 - left x. On another size: groups keep their distance to their own edge, the middle stays in the middle; the camera hole and rounded corners (WindowInsets) are kept clear.

| What | Centre | Drawn | Touch area |
|---|---|---|---|
| LT / RT | 90,52 / 734,52 | 100 x 56 | 108 wide, y 28 to 84 |
| Depth rail | 148,52 / 676,52 | 8 x 48 | none |
| LB / RB | 216,52 / 608,52 | 100 x 56 | 108 wide, y 28 to 84 |
| Back / Start | 334,52 / 490,52 | 60 x 44 | 68 wide, y 28 to 84 |
| Guide (plain ring) | 412,52 | 48 round | 64 wide, y 28 to 84 |
| Left stick at rest | 134,190 | base 120, knob 64 | whole free left half, y 96 to 352, x from 32 |
| Right stick at rest | 560,284 | base 120, knob 64 | whole free right half, y 96 to 352, x to 792 |
| D-pad | 264,284 | cross 132, arms 46, plate 144 | circle 152; eight directions by angle; dead middle 24 |
| Y / A / X / B | 690,134 / 690,246 / 634,190 / 746,190 | 64 round, plate 188 | 72 round |
| Leave / Settings | 384,332 / 440,332 | 48 x 48 | 56 x 56 |
| PC's name with dot | 412,286 | text | none |

Small: A B X Y 60 drawn, 66 touch, 52 from the middle. Large: A B X Y 72 drawn, 79 touch, 60 from the middle at 690,188 (plate 204), right stick to 548,290, sticks' base 132. The rest as medium.

- **Stick:** starts where the thumb lands in its area and follows from there; a full push is 48 from that point at 100 %. Let go: back to its drawn place and to the middle. Tap twice and hold: L3 / R3 for as long as it is held, and the stick still moves.
- **Trigger:** full at once. Sliding down from where the finger landed eases it off, to nothing after 56; sliding up again brings it back.
- **D-pad and A B X Y:** a finger may slide from one to the next. Two buttons with two fingers, always. A finger landing between A and B presses the nearer one.
- A finger belongs to what it landed on (stick, trigger, D-pad, plate, upper button) until it is lifted.
- **Light:** outside the thumb, as drawn: plate rim and quarter for A B X Y and the D-pad, bow at 96 for a stick, colour coming down plus the rail for a trigger, thick rim for L3 / R3. Pressed is the accent. Letters: Y amber, B pink, A green, X cyan, from the app's own colours in each theme.
- **Leave and Settings** are asleep and faded while anything is held. Leaving: hold the cross 0.6 s, a ring fills round it; a short touch says "Hold to leave". Back does not close: it says "Hold the cross to leave"; a second Back within 2 s leaves. TalkBack: a double tap leaves at once.
- Home swipe, call, lock, any cancelled touch: everything is let go. Out of sight the controller is out; back on the page it is in again.
- Dark, black and light theme as drawn.

## 4. Settings (sheet from the second small button), kept on the phone
| Row | Values | At first |
|---|---|---|
| Button size | Small, Medium, Large | Medium |
| Stick feel | 50 to 150 % in tens, Calm to Quick; full push at 48 / feel | 100 % |
| Vibrate with the game | on, off | on |
| Tick when I press | on, off | on |
| Aim by turning the phone. "Only while LT is held." | on, off | off |
| Show the PC's screen behind the buttons | on, off | off |

- **Vibration:** strength = max(large, small / 2) of what the game asks. A one-shot of at most 1 s, renewed while the game goes on, so that a lost "stop" ends by itself. Without strength control (`hasAmplitudeControl`): on from 40 of 255. No ticks while it shakes. While the PC is locked the phone does not shake, and after that only once the game asks again.
- **Aim by turning:** while LT is held, turning the phone is added to the right stick. Below 1.5 degrees a second nothing; above, from 24 % (the usual dead zone of games) evenly to a full push at 120 degrees a second, times stick feel. The sensor listens only while LT is held and the switch is on. No gyroscope: the row is not there.
- **Screen behind:** the picture of the screen preview, whole, black at both ends, with the buttons 76 % navy and a light rim in every theme, no dots. Only when the PC lets the phone see its screen; otherwise the row is off and says "Turn on \"Let the phone see this screen\" in Tether on the PC." It is a connection of its own and must never hold up the controller.

## 5. Texts not on the drawing
- Driver missing: "My-PC needs a driver first. Tether on the PC has the button to its download page."
- Driver switched off: "The gamepad driver on My-PC is off. Restart My-PC, then try again."
- Driver too old: "The gamepad driver on My-PC is too old. Tether on the PC has the button to its download page."
- Another phone has it: "Another phone is the gamepad of My-PC now."
- Right missing: "Tether on My-PC runs as administrator. Start it normally, then try again."
- Anything else: "The gamepad did not start on My-PC. Try again." with "Try again".
- Each stands on the empty page with a "Leave" button that leaves at once.
- Link lost: the dot turns amber and the name reads "Connecting to My-PC…"; it goes on trying while the page is seen. Only when the PC itself ended three connections in a row within 5 s each (an error of the driver that nobody knows) it stops and says "Anything else".
- PC locked: "My-PC is locked".
- This phone removed on the PC: no text here, the page is left for Home, which says so.
- First visit, once: "Some online games with anti-cheat may refuse a controller like this."

PC app, Settings, Phones, under "Screen": group "Gamepad", as drawn. Driver missing: "A driver is missing" / "Games see your phone as a controller only with ViGEmBus. Install it, then try again." / "Open download page". Too old: "The driver is too old", same second line and button. Off: "The driver is off" / "Restart this PC, then try again." without a button. Ready: "Ready" / "Open Gamepad on your phone to play.", no button. While Tether runs as administrator, whatever the driver is: "Tether runs as administrator" / "Quit Tether and start it normally, then open Gamepad on your phone.", no button. The browser opens only on a click, at https://github.com/nefarius/ViGEmBus/releases/latest.

## 6. The link
- A connection of its own on today's port and encryption, turned into a stream as the screen is. The phone sends the whole controller in 16 bytes: on every change, at most every 8 ms, and every 50 ms without one. The PC answers each with 8 bytes that carry the rumble.
- Fixed size: nothing to parse, every bit pattern is a valid controller. Over 250 messages in a second closes the connection.
- State gets `gamepad: bool`: the PC knows it, and phones may use mouse and keyboard. It does not look at the driver. Missing means false; the phone never sends the request to a PC without it.

```rust
// types.rs
State { gamepad: bool }                       // serde(default)
Request::Pad { ask: PadAsk }                  // struct PadAsk {}  room for later, serde(default)
Response::Pad ; Response::NoPad { why: PadNo }
enum PadNo { NoDriver, DriverOff, DriverOld, Taken, NotAllowed, Failed, #[serde(other)] Unknown }
// pad.rs
struct PadState { buttons: u16, lt: u8, rt: u8, lx: i16, ly: i16, rx: i16, ry: i16 }  // XInput's bits, up is positive
const LEAVE: u16 = 0x0800;                    // unused by XInput: "page closed", never given to the driver
struct PadFrame { count: u32, state: PadState }                  // 16 bytes, big-endian
struct PadReply { count: u32, large: u8, small: u8, flags: u8, spare: u8 }  // 8 bytes; flag 1 = PC locked
```
Bridge to the phone (exact):
```kotlin
external fun padStart(handle: Long, ask: String): String          // {"ok":null} or {"error": code}
external fun padSend(handle: Long, keys: Int, sticks: Long): Long // never waits for an answer
// keys: buttons shl 16 | lt shl 8 | rt. sticks: lx, ly, rx, ry, 16 bits each, lx on top.
// answer: bits 0-7 large, 8-15 small, 16-23 unanswered, 24-47 delay in µs, 48 not sent, 49 PC locked; below 0 = ended
```
Error codes of padStart: `pad_no_driver`, `pad_driver_off`, `pad_driver_old`, `pad_taken`, `pad_not_allowed`, `pad_failed` (also for unknown), and those of every call. After padStart the handle takes only padSend, `close` and `cut`. With 8 messages unanswered padSend sends nothing and says so (bit 48).

## 7. Safety on the PC
- The right is checked for every message under the same gate as mouse and keyboard. Taking the right away, forgetting the phone and stopping Tether let go of everything first, then take the controller out.
- 500 ms without a message, or a locked PC: everything is let go. LEAVE: controller out at once.
- Link lost: let go at once, controller stays in for 10 s for the same phone, so that a game does not pause for a short gap; then out. The same phone may take over its own controller at any time; another phone hears `Taken`.
- A report the driver refuses is repeated for up to 3 ms, and comes again with the next message: a lost "let go" must not leave a button stuck.
- If Tether dies, the driver takes the controller out by itself.

## 8. The driver
Own calls behind a trait, no new crate. Found by the interface `{96E42B22-F5E9-42F8-B043-ED0F932F014F}`. Ready: found, opens, version call answers. Old: driver version (DEVPKEY_Device_DriverVersion) below 1.17; release 1.22 carries 1.21.442, so never test for 1.22. Off: no interface, but the service key exists. Missing: neither.
