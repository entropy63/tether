# Screen preview: choosing a screen, Fit and Fill; and a notification that stays

For phone 0.8.0, together with the touchpad spec of the same day. Only 1440p, added a
day later (section 2), changes the PC and the messages. Status: approved on 26 December 2026.

## 1. What is wanted

1. Choose which of the PC's screens is shown, without hunting for it.
2. The full screen button is not on the small picture.
3. Full screen can fill the phone's own shape: a choice of **Fit** and **Fill**.
4. "Clear all" does not get rid of Tether's notification. The person can, by hand.

**Not included:** Stretch, changing the PC's resolution to the phone's shape, more than one
screen at once, notification access.

## 2. The small preview

The row under the picture holds, from left to right:

| Button | Shown | Tap |
| --- | --- | --- |
| The screen's name, with the monitor icon | Only when the PC has more than one screen | Opens **Screen to show** |
| "720p · 30" | Always | Preview settings, as today |
| "Scale 150%" | As today | As today |
| Full screen icon, 48 dp wide | While there is a picture | Full screen |

Nothing lies on the picture any more except the PC's pointer. While a new display scale is
on trial, "Keep" and "Back" take the place of the first three.

Short of room (under 180 dp, when typing) the row is left out as today, and the full screen
button stands to the right of the picture, level with its lower edge. The picture is made
narrower if the button would not fit beside it.

### From edge to edge (phone 0.8.1)

Upright, the picture runs from the left edge of the phone's screen to the right one, with
sharp corners and no line around it. A 16:9 screen is then 9/16 of the phone's width high;
other screens that are wider than high are as high as their shape makes them. The header, the
row of buttons and everything below keep their 14 dp from the edges.

- **Room:** the touch area gives way first, down to 56 dp (before: 96), and no row goes. Only
  then does the picture get narrower. On a low touch area
  the word "Scroll" and then the mouse icon are left out rather than cut off.
- **Narrower than the phone** (no room): the picture stands in the middle of a plain
  band that runs from edge to edge. An upright screen does too; its band is as high as a 16:9
  picture. In a low window the full screen button lies on the band, 14 dp from the edge.
- **While the phone's keyboard is open** the page's top bar and the buttons of the picture are
  gone; only the two of a display scale on trial stay. "Hide keyboard" is a small key at the end
  of the last row of keys (else of the click buttons, else a bar 40 dp high) and takes no tap for
  its first 300 ms. Room goes to the rows of keys and 56 dp of touch area, the picture up to the
  phone's width, the touch area up to 160 dp, the click buttons, then the touch area. The page
  changes once, when the keyboard begins to come or is gone, and stands still while it slides.
  Lying down, the row with the key is the first beside the touch area. A keyboard that floats, or
  is lower than 100 dp, changes nothing but the word on the bar: "Hide keyboard".
- **Words** in place of a picture have the whole band. It has the shape of the screen that is
  shown or asked for, and 16:9 as long as that is not known, so nothing jumps when the picture
  comes. Only the first picture of a screen with another shape can move what is below it.

Full screen, and the phone lying down, are as they were.

### 1440p (27 December 2026)

**Resolution** in Preview settings has 540p, 720p, 1080p and 1440p. What a phone starts with
stays: 720p at 30 on Wi-Fi, 540p at 10 on mobile data. A screen with fewer lines is sent in its
own size, as with the others.

| Frames a second | 10 | 15 | 30 | 60 |
| --- | --- | --- | --- | --- |
| 1440p, at most, Mbit/s | 3.8 | 5.1 | 8.5 | 13.6 |
| 1440p, at most, GB an hour | 1.8 | 2.3 | 3.9 | 6.2 |

A PC from before this refuses the height 1440. So `State` gets `"p1440": true` from every PC that
can show its screen, also while the switch there is off; missing reads as false. With a PC
that does not say it, 1440p is not listed, and a phone that has it chosen asks for 1080p and
shows that. The choice itself is kept, also when only the frames a second are changed
meanwhile, and holds again with a PC that can.

### Screen to show

A sheet with one box for each screen, to scale and placed as Windows has them (`x`, `y`,
`width`, `height`), each with its name and size. The one shown is marked. A tap shows that
screen and closes the sheet. Each box can be touched on at least 48 dp, so very uneven
screens are drawn less than to scale. If a PC sends no sizes, the boxes are equal and in a row.

"Screen shown" leaves Preview settings, so that there is one place for it.

The choice holds while the Keys page is open, in the small picture and in full screen, and
starts at the main screen again after that, as today. The PC's pointer stays where it is:
if it is on the other screen, it has to be slid over.

## 3. Full screen

The menu gets two rows of choices under "Touch works as":

- **Picture: Fit, Fill.** Fit is today's: the whole screen, with bars. It is what a phone
  starts with. The choice is kept on the phone (`fill` in `ScreenPrefs`).
- **Screen:** one choice for each screen, three to a row, in place of today's row that
  steps to the next one. Only with more than one screen.

### Fill

> Replaced by "Match phone": the monitor takes the phone's shape, and nothing is cut off or slid.

The picture keeps its shape and is made as large as it takes to leave no bar. On a phone of
19.3:9 with a PC screen of 16:9, all of the width and about 83% of the height are seen.
A screen that is narrower or upright shows less of its height; one that is wider than the
phone loses some of its width instead.

What is seen moves so that everything can be reached:

- **Touchpad:** when the PC's pointer comes nearer than 15% to an edge of the view, the
  picture slides just enough to keep it that far in, until the picture's own edge is
  reached. While the pointer is on another screen the view stays where it is.
- **Touch:** a handle under the keyboard button. Dragging it slides the picture under it.
  Shown only with Fill and Touch. The view does not follow the pointer here, or the picture
  would move under the finger.

A touch still lands on the spot of the PC that is under the finger. The view starts at the
pointer, or in the middle. With the phone's keyboard up the same rules hold in the room left.

The picture is only drawn larger: nothing more is sent, so Fill costs no data and no work
on the PC. It looks slightly less sharp than Fit.

### The side buttons

Where they lie on the picture, they fade to 40% after 3 seconds without a touch on them. A
tap on a faded button works at once. They do not fade while the menu is open, while a screen
reader is on, or when they stand on a bar.

## 4. The notification

### What Android allows

- Samsung's Clear button also removes notices marked as ongoing (One UI 7).
- An app is told that its notice was cleared, not whether by Clear all or by a swipe.
- An app is not allowed to cancel the notice of its own running foreground service. This was
  read from a summary of Android's source, not from the lines themselves. An ordinary notice
  with another number is free to be cancelled.
- Tried on a Galaxy S23 Ultra (Android 17) on 26 December 2026: a cleared notice came back
  each time, Hide took the ordinary one away for good, and the service was still running
  after that. Cancelling the service's own notice was not tried; nothing here relies on it.
- A notice's buttons are seen only once it is unfolded. What is to be pressed on a folded one
  has to be in a view of the app's own, and there Android asks for no unlocking.

### What happens

| State | Shown | Next |
| --- | --- | --- |
| Normal | The service's own notice, with **Hide** since 0.8.1 | Cleared in any way: **Returned**. Hide: the app cancels it; gone: **Hidden**, still there: **Asking** |
| Asking | The same notice; its line is "Swipe away to hide it" | Cleared in any way: **Hidden**. After a minute: Normal. Hide: tried again, and a new minute |
| Asking, phone locked | "Unlock, then swipe away to hide it" | The minute does not run; unlocked, a new one starts |
| Returned | An ordinary, ongoing notice with the same text and buttons | Cleared in any way: posted again. Hide: **Hidden**. If the service's own is there too, both are taken away, that one as in Normal |
| Hidden | Nothing | Sync turned off and on, or the phone restarted: Normal |

- Only one of the two is ever there. In Returned and Hidden, status changes no longer post
  the service's own notice, which today brings it back.
- Android shows three buttons. These are Hide, "Sync off" and, as today only when connected,
  the audio button.
- Whether the cancelled notice is gone is looked at once, 0.4 seconds after Hide. A change of
  status in that moment posts nothing.
- Android lets nobody swipe an ongoing notice away while the phone is locked.
- The minute stands still while the phone sleeps: nothing wakes it for this. So by the clock it
  can take longer until the notice is Normal again.
- It is posted again only when something on it has changed.
- Hide does not ask for the phone to be unlocked. It changes nothing on the PC and sync goes on.
- The state lives in memory. If Android ends the app and starts it again, it is Normal.
- It is posted again at once and silently, once for each time it was cleared.
- "Clipboard sync is off", "Tap to resume" and the notices about files stay as they are.

### Folded (phone 0.8.1)

Folded, the notice has the title, the line and at the right a button for each, without words:
the sound (only when connected and known), "Sync off" and Hide. Each is 40 dp wide and 48 high
and has its name for screen readers. With 48 dp the words beside three of them could not be read.

- The view is Android's `DecoratedCustomViewStyle` around a small layout, with the system's own
  colours and text styles for notices. Android gives it 48 dp of height, so long lines and large
  text get smaller, or two lines, before anything is cut off.
- Unfolded there are the words and Android's labelled buttons, and these icons not again.
- **On a locked phone** only Hide is left of the icons. The app looks at the lock when the screen
  goes off or on and when the phone is unlocked, which it is told anyway. An icon that is still
  there for a moment does nothing. The labelled buttons ask for unlocking as before.

**If the trial on the phone fails**, this section stops there and is decided anew.

## 5. Parts

| Part | Job |
| --- | --- |
| `ui/screen/ScreenPane.kt` | The row, the full screen button beside or under the picture |
| `ui/screen/ScreenPicker.kt` (new) | The sheet, and placing the boxes as plain arithmetic |
| `ui/screen/FillView.kt` (new) | Size, sliding and limits of the picture as plain arithmetic |
| `ui/screen/FullScreen.kt` | Menu rows, Fill, the handle, fading |
| `ui/screen/ScreenPreview.kt`, `screen/ScreenPrefs.kt` | Carry and keep the choices |
| `clip/Notices.kt`, `clip/SyncNotice.kt`, `clip/ClipboardEngine.kt`, `quick/SwitchReceiver.kt`, `res/layout/notice.xml` | The notice, its states and its folded view |
| `docs/NOT-TESTED.md` | What only the real phone shows |

## 6. Tests

- **Picker:** side by side, stacked, left of the main screen (negative `x`), very uneven, no
  sizes, one screen only.
- **Fill:** 16:9, 16:10, ultra wide and upright screens; the limits at every edge; pointer
  near an edge, gone, and back; touches land on the right pixel in the middle and corners;
  Fit gives exactly today's sizes.
- **Notice:** each line of the table in section 4; a status change in each state; sync off
  and on; the service started again; only one notice at a time.
- **Pictures:** the row with one and two screens, typing, scale on trial, the sheet, the menu,
  Fill with and without the handle, large text, dark and light. Compared with the drawings.
- The whole phone test suite and lint still pass.

**Only the real phone can show:** the trial in section 4, Clear all and a swipe on One UI,
how sliding feels, sharpness, and whether the handle gets in the way of Android's own gestures.
