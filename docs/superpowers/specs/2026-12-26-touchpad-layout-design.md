# Touchpad: rows, sensitivity, smooth pointer, pinch to zoom, middle click

For PC 0.11.0 and phone 0.8.0. Built on `screen-preview`. Status: approved on
26 December 2026; the middle click (section 5a) was asked for after that, the same day.

## 1. What is wanted

The person using the phone as the PC's touchpad can:

1. move the touch area and the buttons,
2. make the touch area bigger or smaller,
3. turn pointer smoothing on or off, for slow links where the pointer skips,
4. set how sensitive the touchpad is,
5. pinch with two fingers to zoom on the PC,
6. tap with three fingers for a middle click.

Chosen: **option A, rows**. Everything is a full-width row; rows change order, the touch
area changes height, rows can be hidden. Nothing goes beside the touch area.

It succeeds when each of the six works on the real phone and PC, the screen still works
lying down, with the keyboard up and with the PC's screen showing, and a phone that
changes no setting looks and feels as before, apart from the new button, pinching and the middle click.

Assumed, not said by the person: the choices stay on this phone, one layout serves
every paired PC, and pinching is always on (no switch).

**Not included:** free placement, buttons beside the touch area upright, own sizes for
the button rows, several saved layouts, gamepad, scroll speed. The
notification and the screen preview have their own spec of the same day.

## 2. Keys screen

A new button with the tune icon sits last in the header, after the PC's name and the
screen button. It opens and closes **Touchpad settings**. Without a saved layout the
rows are today's, in today's order and sizes.

### Layout rules

Rows: `pad`, `clicks`, `modifiers`, `keys`, `keyboard`.

| Situation | What happens |
| --- | --- |
| Upright, enough room | Rows in the saved order, hidden ones left out, 10 dp apart (8 dp between modifiers and keys, as today) |
| Touch area taller than the room left | It is drawn smaller; the saved height is kept |
| Not even 96 dp left for it (56 dp with the PC's picture showing and the keyboard down, since phone 0.8.1) | As today: the clicks go first; the keys and then the modifiers go only when less than 56 dp would be left. The keyboard row stays if it is not hidden |
| PC's screen showing | The picture stays on top and gets what the rows leave, as today. Since 0.8.1 the touch area gives way to it, down to 56 dp |
| Lying down | Touch area on the left, the other visible rows in today's 280 dp column, in the saved order; without a saved order, in today's |
| PC too old for held keys | The `modifiers` row shows today's "Update Tether" line, unless hidden |

The touch area can never be hidden. Its default height is 330 dp, the least is 160 dp and
the most is what the other visible rows leave. Messages ("Windows doesn't allow this…")
stay over the top of the touch area, wherever it is.

The scroll strip is on the right (default), on the left, or off. Two fingers scroll in
every case.

## 3. Touchpad settings

A panel at the bottom, not a blocking sheet: the touch area above it keeps working, so
each change is felt at once. While it is open only the header and the touch area are
shown above it, wherever the layout puts the touch area. Lying down, the panel takes the
place of the button column. It scrolls if text is large. Back, a pull down or the tune
button closes it.

| Control | Behaviour |
| --- | --- |
| **Sensitivity** | Slider, 50% to 400% (200% before 0.8.1) in steps of 10, starts at 100% (today's speed), with a mark at 100%. Ends: "Slower, more exact" and "Faster" |
| **Smooth pointer** | Switch, off at first. "Evens out jumps on a slow connection. The pointer follows a moment later." |
| **Arrange buttons** | Opens Arrange. "Move, resize or hide the touch area and buttons." |

- Under the title: "Changes work at once. Try them on the touch area above."
- PC not connected: that line reads "Connect to your PC to try changes here." Settings
  can still be changed.
- PC too old for smoothing: the switch is off and disabled, with "Update Tether on the PC
  to use this." The saved choice is kept.

Sensitivity multiplies the pointer's gain in `PointerSpeed`, after the slow/fast curve.
What is less than a pixel is still carried over. It applies to the Keys screen and the
touchpad in full screen. It changes neither scrolling, nor pinching, nor touch mode.

## 4. Arrange

Replaces the Keys screen's content; the bottom bar, the PC's picture and the phone's
keyboard are hidden. Nothing done here reaches the PC. Anything held on the PC is let go
on entering.

- **Move:** each row has a handle on its left. Dragging it lifts the row, and a dashed
  gap shows where it lands. The list scrolls when a row is dragged near an edge.
- **Resize:** a "Pull to resize" bar on the touch area's lower edge changes its height,
  within the limits of section 2.
- **Hide:** an eye at the right of each row except the touch area. A hidden row stays in
  the list, faded.
- **Scroll strip:** Left, Right, Off, inside the touch area.
- **Put everything back** returns the draft to the defaults.
- **Done** saves. **Cancel** and Back drop the draft. Leaving the tab drops it too.
  Turning the phone keeps it. Arrange itself scrolls when the phone is lying down.

Screen readers get "Move up", "Move down", "Hide" and "Show" actions on each row, and
"Bigger" and "Smaller" on the touch area. Every handle can be touched on at least 48 dp.
Drag start and each change of place give a short vibration.

## 5. Pinch to zoom

Two fingers on the touch area either scroll or zoom, never both in one touch:

- Whichever comes first decides: the middle between the fingers has moved 6 dp (scroll,
  as early as today) or the distance between them has changed by 12 dp (zoom). If both
  come at once it is a zoom, so a pinch with a resting thumb works. The choice holds
  until all fingers are up.
- Spreading zooms in, closing zooms out: one wheel notch (120) for each 24 dp of change
  in distance. Only whole notches are sent, as many programs ignore parts of one.
- Two fingers tapped without moving stay a right click.

Sent as `hold ctrl down`, `scroll`, `hold ctrl up`, which PC 0.8.0 and later already
know. No new message. Ctrl goes down with the first notch and is let go when a finger
lifts, the touch is cancelled or the session closes. The PC's own 3 seconds of silence
still guard it, and the phone keeps saying "still here" while Ctrl is held. If the Ctrl
toggle is already on, that hold is used instead: a locked Ctrl stays on, and a "once" is
used up when the fingers lift, as scrolling does today. With another toggle on (Win, Alt or Shift), or on a PC without held keys
(`modifiers` false), two fingers only scroll.

It also works on the full screen's touchpad. Touch mode there already pinches by itself.

Limit: it zooms where Ctrl and the wheel zoom (browsers, Office, most picture viewers).
Other programs do whatever they do with Ctrl and the wheel, often plain scrolling.

## 5a. Middle click

Three fingers put down and lifted within 300 ms, none of them moved more than 6 dp, is a
click of the middle mouse button. In a browser that opens a link in a new tab and closes a
tab. The limits are those of the two-finger tap. A fourth finger, a slide, or three fingers
after a scroll or zoom has begun do nothing, as today. It is a click only: it cannot be held
to drag. It also works on the full screen's touchpad, not in touch mode.

The phone can send only left and right today, so this needs both new versions:

- `button` and `click` take `"button":"middle"`.
- `State` gains `"middle": true`. Missing (an older PC) reads as false, and three fingers
  then do nothing, as today: an older PC refuses a message with a word it does not know.
- Swapping left and right in Windows does not change it.

## 6. Smooth pointer

### Why the pointer skips

`InputSession` has one message on its way at a time. Moves made while it waits for the
PC's answer are merged into the next one. At home the wait is a few milliseconds. Over a
relayed connection it can be 100 to 300 ms, so the pointer jumps a few times a second.
Smoothing on the phone cannot help, since the jump is made by the wait. **The PC has to
spread each jump out.** This comes from reading the code; the real delay on mobile data
has not been measured.

### Message

- `State` gains `"smooth": true`. Missing (an older PC) reads as false.
- `move` gains an optional `over`: `{"do":"move","dx":140,"dy":-32,"over":180}`, the
  milliseconds the finger took (at most 40 for each move Android reports, so that a rest before it does not count). Merged moves add theirs up. Sent only when the switch is
  on and the PC said `smooth`. Left out means "at once", as today. The phone
  stops counting at 1000. Valid: 0 to 1000; anything else makes the message invalid like any other bad value.

### On the PC

- `over` under 16 ms: moved at once. So at home nothing trails.
- Otherwise the move is spread evenly over `over`, at most 200 ms, in steps of about
  8 ms. Whole pixels are sent, the rest is carried, and the total is exact.
- A new move while one is gliding: what is left and what is new are spread together over
  the new time. So delay never piles up.
- Any other event (click, button, key, text, wheel, held key, touch) first finishes the
  glide at once. A click therefore lands where the pointer was sent.
- The phone gets its answer at once, not after the glide.
- The glide is **dropped**, not finished, when the phone is removed, its connection ends
  or is replaced, Tether closes, or the PC is locked. After "Remove" returns, the pointer
  does not move again.
- It needs no thread and no timer while nothing glides.

Cost: on a slow link the pointer arrives up to 200 ms later than without it. That is why
it starts off.

## 7. Stored on the phone

`TouchpadPrefs`, its own preferences file, like `ScreenPrefs`:

| Key | Value | Default |
| --- | --- | --- |
| `order` | Row names, comma separated | today's order |
| `hidden` | Row names, comma separated | empty |
| `pad_height` | dp, or missing | missing (330) |
| `strip` | `left`, `right`, `off` | `right` |
| `sensitivity` | 50 to 400 | 100 |
| `smooth` | true or false | false |

Reading never fails: unknown names are ignored, missing rows are added at their default
place, doubles count once, numbers are brought into range, `pad` in `hidden` is ignored.

## 8. Parts

| Part | Job |
| --- | --- |
| `input/TouchpadPrefs.kt` (new) | Read and save section 7 |
| `ui/keys/PadLayout.kt` (new) | Layout as data and the rules of section 2, without Compose |
| `ui/keys/KeysScreen.kt` | Draw the rows from a `PadLayout`. The rows' composables move to `ui/keys/KeyRows.kt`, as the file has 643 lines |
| `ui/keys/TouchpadPanel.kt` (new) | Section 3 |
| `ui/keys/ArrangeScreen.kt` (new) | Section 4 |
| `input/Touchpad.kt` | Sensitivity, pinch, the three-finger tap, the time a move took |
| `input/InputEvents.kt`, `InputSession.kt`, `Modifiers.kt` | `over`, adding it up, pinch's own hold of Ctrl |
| `ui/screen/FullScreen.kt` | Sensitivity, pinch and smoothing there too |
| `crates/tether-link/src/types.rs` | `State.smooth`, `State.middle`, `MouseButton::Middle`, `Move.over`, limits |
| `crates/tether-control/src/windows/input.rs` | The middle button |
| `crates/tether-control/src/glide.rs` (new) | The spreading as plain arithmetic with a given clock |
| `crates/tether-control/src/input.rs` | Start, finish and drop a glide |
| `docs/phone-keys.md`, `docs/NOT-TESTED.md` | The message; what only real devices show |

## 9. Tests

Written before the code they cover.

- **Layout:** each line of the table in section 2; damaged and unknown stored values.
- **Sensitivity:** 100% gives exactly today's moves; 50%, 200% and 400%; slow moves are not lost;
  one move farther than a message allows (5000 pixels) goes in parts, in the same direction.
- **Pinch:** in, out, whole notches, scroll starts as early as today, zoom with
  a resting thumb, no change midway, right click
  still works, Ctrl let go on lift, cancel and close, Ctrl toggle already on, other
  toggles on, PC without held keys.
- **Middle click:** three fingers tapped; too slow, moved, a fourth finger, after a scroll;
  nothing sent to an older PC; the same button when left and right are swapped.
- **`over`:** added up when merged; not sent when off or to an older PC; bounds.
- **Glide:** exact totals, 200 ms at most, no piling up, finished before a click, dropped
  on remove, disconnect, close and lock, nothing running when idle.
- **Over the real link** on one machine: old phone with new PC, new phone with old PC.
- **Pictures:** settings, Arrange, a changed layout, lying down, with preview, with the
  keyboard up, large text, dark and light. Compared with the agreed mock-ups.
- The whole Rust, phone and page test suites, and lint, still pass.

**Only the real phone and PC can show:** whether smoothing feels better on mobile data and
200 ms is the right limit, whether pinching feels right at 24 dp a notch,
whether a three-finger tap is caught reliably within 300 ms and Samsung leaves it to the app, whether
Android's own edge gestures get in the way, and how zooming behaves in real programs.
