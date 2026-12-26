# Air mouse: move the PC's pointer by moving the phone

Approved by the owner on 26 December 2026 from the drawing `design/ideas/board-air-mouse.png` (outside the repo): "Build it, as drawn, right after the app launcher". Phone only; the PC needs nothing new. Goes out with phone 0.9.0.

## What it is
A new button in the top bar of the Keys page, beside the screen button, switches the air mouse on and off. On, the touch area shows a round field. The page title becomes "Keys" to make room. A phone without a gyroscope does not show the button. The switch is off each time the app starts; the settings are kept.

## Moving the pointer
- **Hold** (default): the pointer moves only while a finger rests on the circle. "Hold and move the phone / Tap to click", then "Moving / Let go to stop".
- **Toggle**: a tap on the circle starts, another stops. "Tap to start", then "Moving / Tap to stop".
- Turning the phone left or right moves the pointer left or right, tilting it up or down moves it up or down, **however the phone is rolled in the hand** and also lying down: taken around the direction of gravity, not the phone's own axes.
- The pointer rests when the phone rests: slow drift and a trembling hand do nothing, without a step when a slow movement begins. Quick turns go further than slow ones, evenly. Nothing is lost in rounding. No movement is sent for the tap that clicks: from the finger's landing until 60 ms later, and from its lifting, nothing moves; the same for 60 ms after a button is pressed or let go, on the page or by volume.
- **Speed** 50 to 400 % in steps of 10, 100 by default, of its own and apart from the touchpad's. At 100 % about 30 degrees cross a 1920 wide screen at normal pace.
- Sent through the way touchpad movement goes today, with `over` when the PC is `smooth`. At most as many messages as the touchpad sends.

## Clicking
**Screen** (default): Hold: a tap on the circle (under 200 ms, hardly moved) is a left click, a tap with two fingers a right click. Toggle: a tap beside the circle is a left click, two fingers a right click. Dragging beside the circle, the scroll strip and the click buttons work as on the touchpad.
**Volume buttons**: volume up is the left button, volume down the right one; pressed and let go like a real button, so holding drags. They are taken only while the air mouse is on, this page is open, the app is in front and the PC answers. Otherwise they change the sound as always. The system's volume bar does not show while they are taken. Key repeat does nothing. Those of a headset or a remote stay Android's. On the screen only a tap on the circle no longer clicks; taps beside it work as on the touchpad.
A second finger on the buttons on the page works while a finger holds the circle.

## Settings
While the air mouse is on, the button at the top right opens its own panel: "Move the pointer" (Hold, Toggle), "Click with" (Screen, Volume buttons), the small list that says which does what, exactly as in the drawing, and "Speed". While it is off, the touchpad's panel opens as today.

## It stops
When the page or the app is left, the screen goes off, a call comes, the PC is lost or refuses, the screen preview goes full screen, or the switch goes off: sensor off at once, held buttons let go, Toggle back to "Tap to start". Toggle also ends by itself when the pointer has not moved for two minutes, as with the phone put down; a tap starts it again. Turning the phone's screen direction does not stop it nor jump.
While the air mouse is on and this page is showing, the screen has the direction it had when it was switched on, so that rolling the phone in the hand does not turn it, in Hold and in Toggle. Another page, another app and the full screen preview have their own; coming back from them it is that direction again, however the phone is held by then. When the switch goes off the screen is free.

## Cost
The sensor runs only while the pointer moves (Hold: while held; Toggle: while started), at the game rate. Nothing else changes. The screen stays on while the pointer moves, as the preview does today, not longer.

## Reach
Screen reader: the circle is a button that says what it does and its state; Hold offers "Start" and "Stop" as actions. Targets of 48 dp, text to 2x, 360 dp, lying down, light, dark, black. Reduced motion: no pulsing.
Volume buttons while the app is not in front are not part of this.
