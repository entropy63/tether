# The phone as the PC's camera

An app on the PC opens the camera "Tether phone camera", the PC calls a phone, and the phone sends
its video until the app lets go. Over the normal Tether link (TLS, paired devices only), at home
only. Same JSON envelopes as the rest of `tether-link`; the phone asks, the PC answers.

**Off until it is switched on at both ends.** With the switch off on the phone the PC does not call
it; with the switch off on the PC it calls nobody and takes no video. Of a picture nothing is kept
and nothing is written to a log, neither here nor there: a log says how many bytes, and why it ended.

What the PC's own pages ask is in `camera-page.md`. What nobody has tried yet is in `NOT-TESTED.md`.

## Does the PC support it?

`State` gets `"camera"`:

| | |
| --- | --- |
| missing or `null` | an older PC, or one that cannot. **Send none of what is below**: an older PC drops the connection on a request it does not know |
| `false` | the switch on the PC is off. Nobody is called |
| `true` | on. It does not say that an app uses the camera now |

An older phone never speaks of a camera in its wait, so a newer PC never calls it.

It also gets `"camera_chosen"`, which device is the camera, and `"camera_front"`, which side of **this**
one is used:

```json
{"camera":true,"camera_chosen":{"here":false,"name":"My tablet"},"camera_front":true}
```

- `here`: it is this one. `name`: what the PC calls it, as in its list of phones.
- `camera_front`: true for the front, false for the back. See "Lens and size".
- `camera_chosen` is missing: an older PC, none is chosen, or this phone has not spoken of a camera in a
  wait since the PC started. `camera_front` is missing: this phone has never told of a lens. So an older
  phone gets neither.
- The phone asks for the state every few seconds anyway while Tether is on the screen: that is how an open
  page learns of a change. There is no wait for it, and no question more.

## The calls in Kotlin

In `Native` (all block, off the main thread):

```kotlin
external fun waitAll(handle: Long, secs: Int, seen: Long, paused: Int, downloads: Long, camera: Int, cameraSeen: Long, lenses: String): String
external fun cameraStart(handle: Long, call: Long): String
external fun cameraSwap(handle: Long, kind: Int, data: ByteArray, size: Int): ByteArray?
external fun cameraUse(handle: Long): String
external fun cameraSide(handle: Long, front: Boolean): String
external fun cameraNo(handle: Long, call: Long, why: String): String
```

Those that give a `String` give `{"ok": …}` or `{"error": "<code>"}` as every call does.

| Call | Connection | Asked when |
| --- | --- | --- |
| `waitAll` | the one that waits to be called (`RingLoop`) | instead of `waitRing` and `waitWatching`, when `state.camera` or `state.downloads` is not `null` |
| `cameraStart`, then `cameraSwap` | one of its own for each call, opened **at home only** (`open` with `home` true, `away` false and `typed` empty, on Wi-Fi) | after a call, once the camera may be opened |
| `cameraUse` | the one of `cameraSwap` | after `cameraSwap` has given `u` or `v`. Asks nobody, answers at once |
| `cameraSide` | a short one of its own, or any that is free | when the person chooses front or back on the phone, also with Flip |
| `cameraNo` | a short one of its own, or any that is free | after a call, when there will be no video |

## Waiting to be called: `waitAll(handle, secs, seen, paused, downloads, camera, cameraSeen, lenses)`

A phone has one waiting connection, and one wait hears of everything: a call, the pause of its sound,
a finished download, and the camera.

| Parameter | |
| --- | --- |
| `secs` | 120 at most |
| `seen` | the last call the phone rang for, as in `waitRing` |
| `paused` | 1 or 0 as the phone last saw the pause of its sound, or -1 when the PC need not watch it (only with `state.audio_watch`) |
| `downloads` | the last `mark` of finished downloads, 0 for none, or -1 for not said (only with `state.downloads`): see `downloads.md` |
| `camera` | the switch: 0 off, 1 on; **a tablet adds 2**, so 2 off, 3 on. -1: not said, for a PC without `state.camera` |
| `cameraSeen` | the last `call` the phone heard of, 0 for none |
| `lenses` | what this phone can send, as JSON: see "Lens and size". Said in every wait; not looked at when `camera` is -1, so then `""` |

```json
{"ok":{"ring":null,"paused":null,"downloads":null,"camera":{"call":1798812000123,"width":1280,"height":720,"fps":30,"lens":"0"}}}
{"ok":{"ring":null,"paused":null,"downloads":null,"camera":{"call":0,"width":0,"height":0,"fps":0}}}
{"ok":{"ring":null,"paused":null,"downloads":null,"camera":null}}
```

- Each of `paused`, `downloads` and `camera` is -1 unless the PC's state has `audio_watch`, `downloads`
  or `camera`, or when the person wants nothing of it. What is not said is not on the wire. So with all
  three at -1 an older PC gets letter for letter `{"type":"wait","secs":…,"seen":…}`, and a PC that has
  only one of them gets only that one.
- After an answer about one thing the phone asks again at once; what came at the same moment about another
  comes with that answer or the next one, since each has its own number.
- `camera` with a `call` above 0: the PC wants this phone's camera. Keep the number as `cameraSeen`,
  **start the next wait at once**, and answer the call with `cameraStart` or `cameraNo`.
- `call` 0: the call that the phone knew is over, or another phone has it now. Close the camera and
  go on waiting with `cameraSeen` 0.
- `null`: nothing about the camera. The wait ended for something else, or after `secs`.
- A call is told once: it does not come again while `cameraSeen` is its number. After the phone has
  forgotten it (a restart) it comes again.
- `call` is a `Long`. Do not compare sizes: another number is another call.
- Lens and size are only for opening the camera early; what `cameraStart` gives is what counts.
- `{"error":"invalid"}`: `lenses` is not such a list. The handle is still good.

(Below, `camera` 0 and 1 stand for off and on: 2 and 3 on a tablet.)

**When the switch is pressed**, the phone ends the wait it has with `cut` and says so at once:

- On: one `waitAll` with `secs` 0 and `camera` 0, then the normal wait with `camera` 1 and
  `cameraSeen` 0, so that a call that stands is heard again.
- **"Use this phone", with the switch on already: the same as "On".** There is no request of its own for it.
  Another device is the camera then, so nothing is lost by the short "off". The next state says `here`.
- Off: one `waitAll` with `secs` 0 and `camera` 0. After that the phone need not wait any more, unless
  for something else, and then with `camera` 0.

Otherwise a phone whose sync is off, which waits only while the camera is on, would never have been
seen with the switch off, and the PC could not tell that it was chosen just now. Turned on while the PC
cannot be reached, it is not chosen if another one is: the person turns it off and on, or picks it on the PC.

## Which phone is the camera

Up to eight devices can be paired with one PC. **The person chooses one, and it stays that one until
they choose another**, also after a restart of the PC.

- It is chosen by turning the switch on on that device, or by picking it on the PC. While none is
  chosen, that is the first one with its switch on.
- **Only the chosen one is called.** While it is away or its switch is off, no other camera goes on in
  its place: the PC says what is the matter, and calls it when it is back.
- Another one that asks all the same gets `camera_taken`.
- Another one chosen while an app uses the camera: the first one hears "stop" and `call` 0, the second
  one is called, and the app goes on. The call has a new number then.
- The chosen one is removed from Tether: none is chosen, unless exactly one other has its switch on.

A phone whose switch is on and that is not the chosen one sees that in `state.camera_chosen`, with the
name of the one that is.

## Lens and size

**The phone tells what it has, the PC keeps what is chosen, and says what to send.** In `lenses`:

```json
[{"id":"1","front":true,"kind":"front","zoom":100,"most":400,"moves":true,"sizes":[360,540,720,1080]},
 {"id":"0","front":false,"kind":"main","zoom":100,"most":800,"moves":true,"sizes":[360,720,1080,2160]},
 {"id":"2","front":false,"kind":"wide","zoom":60,"most":800,"moves":true,"sizes":[720,1080,2160]},
 {"id":"a","front":false,"kind":"auto","zoom":100,"least":60,"most":3000,"sizes":[720,1080,2160]}]
```

| | |
| --- | --- |
| `id` | the phone's own name for it, 1 to 16 visible ASCII letters. The same one each time, since the PC keeps the choice by it. The PC never reads anything into it |
| `kind` | `main`, `wide`, `tele`, `front`, `auto`, `other` |
| `zoom` | against the main one, in **hundredths**, as every zoom here: 60, 100, 300, 1000 |
| `most` | how far this lens can be zoomed by itself, **without going over to another one**: 800 at most, 100 or missing for not at all |
| `moves` | zoomed in, it can also send a part that is not in the middle: the camera by itself, or Tether cuts it out, see "Moving on a camera that cannot". Missing: no |
| `least` | only for `auto` |
| `sizes` | the **heights** of the 16:9 pictures that lens and H.264 encoder can really do 30 times a second. The width is height / 9 * 16. Those the PC offers are 360, 540, 720, 1080, 1440 and 2160; others may be told |

- **`auto` is not one lens but all of a side together**: the phone goes over from one to the next by itself
  while it zooms, as its own camera app does. One for each side that can, with an `id` of its own, other
  than that of any real lens even if Android opens the same camera for both. `zoom` 100, and `least` to
  `most` is the one zoom across them all, from 20 to 3000. It never moves. The PC opens it like any lens.
- Only lenses that Android lets the app open. At most 8 lenses and 12 sizes each: of more, the first 8
  and the smallest 12 count. A size that is not a multiple of 18 from 360 to 4320, a lens without a
  size and a second one with the same `id` are left out.
- With no lens in it the phone is not called.
- It goes with every wait, about 500 bytes every two minutes, so there is no "tell me again" after a
  restart of either side.

**Chosen on the PC**, for each device: the side, the lens last used on each side, and the quality of each
lens. At first the front, its main lens, 720. The phone's own "Front / Back" is the same value: the last
change counts.

- To show it: `state.camera_front`. To change it: `cameraSide(handle, front)`, which gives the state
  after that, as `state` does. A phone that has no lens on that side stays where it is.
- Changed while the PC cannot be reached: keep it, show it, and tell it once the PC is there again.
- Flip on the phone is `cameraSide` with the other side. The phone need not do anything more: the PC
  says `u` on the video connection, as for a change on the PC.

**Zoom and place** are made on the phone, out of the full picture of the sensor, so that it stays sharp.
`cameraStart` and `cameraUse` give them with the lens:

| | |
| --- | --- |
| `zoom` | hundredths of **this lens**: 100 is its whole picture in 16:9, 250 a part that is 1 / 2.5 as wide and as high. What the person sees on the PC is the total, `lens zoom * zoom / 100`; the phone need not know |
| `x`, `y` | where that part is: 0 in the middle, -1000 at the left or upper edge, 1000 at the right or lower one. In the picture as it is sent, **before** `turn`. Its middle is at `0.5 + x / 1000 * (1 - 100 / zoom) / 2` of the width |

- Always within what the lens has told, so nothing is to be checked against the edges. Without `moves`
  both are 0. The phone does not think about how it is held or about a mirror: the PC does.
- They belong to the lens and are forgotten when the app lets go of the camera. They stay when the
  connection is dialled anew.
- "Switch lens by itself" on the PC means: this side's `auto` is used. A lens chosen on the PC is then a zoom.

**Moving on a camera that cannot.** Many phones zoom only into the middle (Android: `CENTER_ONLY`), the Galaxy
S23 Ultra and Tab S8+ with every lens. There the app cuts the part out itself: the camera gives its whole picture,
and OpenGL draws the part, in the size asked for, for the encoder. The PC sees no difference.

- **Which lenses tell `moves`**: one that is free in Android (`FREEFORM`) does it by itself. One that is not tells
  it too if it can be zoomed and gives a 16:9 picture of 1080 lines or more at 30 a second. `most` stays. `auto`
  never moves.
- It is cut from the largest picture up to 4K that the camera gives at the rate in use. Pixels of the camera across
  the part, with a sensor of 4000:

  | zoom | camera alone | cut from 2160 | from 1440 | from 1080 |
  | --- | --- | --- | --- | --- |
  | 1.5 | 2667 | 2560 | 1707 | 1280 |
  | 2 | 2000 | 1920 | 1280 | 960 |
  | 3 | 1333 | 1280 | 853 | 640 |
  | 8 | 500 | 480 | 320 | 240 |

  So from 4K it is as sharp as the camera's own zoom (720 lines are 1280 across), from 1080 about half as sharp
  once it is moved. From fewer lines it would be worse than that, so such a lens stays in the middle.
- At 60 a second a move never makes it slower: it is cut from the largest picture that Android lists for 60, or from
  1080 lines if the lens does 60 without being listed. So it is softer there than at 30 (the last column).
- **Only when needed**, since it costs warmth. In the middle, and at zoom 100, the camera zooms alone. The first
  move out of it changes the way, a second in the middle changes it back; a drag that only comes through the
  middle does not. The camera stays open and the encoder goes on: the picture stands still for a moment, and the
  part before and after is the same. Every further place is only drawn, with the next picture.
- The part is cut from the picture as the sensor has it, so neither how the sensor sits nor a mirror matters.
- If OpenGL fails, the camera refuses its large picture or no cut picture comes within 2 seconds, the video goes on
  in the middle, the record says "middle only", and the phone tells its lenses anew, this one without `moves`,
  until Tether is started again.

**What is sent** is never more than the app on the PC has opened: the smaller of that and the quality
chosen. Of what the lens has, that is the nearest that is not larger, or else its smallest. A lens that
is not there any more: the main one on that side; none on that side: the other side.

## Sending the video

### `cameraStart(handle, call)`

```json
{"ok":{"lens":"0","width":1280,"height":720,"fps":30,"bitrate":4000000,"zoom":100,"x":0,"y":0}}
```

Send this lens in this size. Should it not open, take the main one on that side, and the nearest smaller
size. `bitrate` is the most the video may use, in bits a second:

| 360 | 540 | 720 | 1080 | 1440 | 2160 |
| --- | --- | --- | --- | --- | --- |
| 1,000,000 | 2,000,000 | 4,000,000 | 8,000,000 | 14,000,000 | 28,000,000 |

From here on the handle takes only `cameraSwap`, `cameraUse`, `cut` and `close`.

| `error` | What the phone does |
| --- | --- |
| `camera_off` | the switch on the PC is off. Nothing; wait on |
| `camera_taken` | another phone is the chosen one. Nothing; wait on |
| `camera_home` | the connection did not come from the home network. Nothing; wait on |
| `camera_gone` | that call is over. Nothing; wait on |
| `invalid` | a `call` below 0. The handle is still good |
| the usual ones (`unreachable`, …) | try again after 0.5, 1, 2, 4, 4 … seconds while the call stands |

After any of these but `invalid` the handle is gone. Only the newest connection for a call counts: an
older one hears "stop".

### `cameraSwap(handle, kind, data, size)`

Sends one packet, the first `size` bytes of `data`, and gives what the PC has said since the last
time: often nothing, an empty array. It waits only while the network takes nothing, for 4 seconds at
most. One thread at a time; `cut` may come from any other.

**`null`: it is over**, and the handle is gone. That is also the answer to a packet that cannot be
(an unknown `kind`, a wrong size), of which nothing is sent.

| `kind` | Body | |
| --- | --- | --- |
| 1 | a picture, 1 byte to 4 MiB | H.264, Annex B |
| 2 | the same, and it stands on its own | with the SPS and PPS in front. The first picture is one |
| 3 | 3 bytes: turn, front, warm | how it is from now on. Sent first, and whenever something of it changes. `turn`: quarter turns to the right until the picture is upright, 0 to 3. `front`: 1 or 0. `warm`: 0 cool, 1 warm (one size down), 2 hot (fewer pictures) |
| 4 | nothing | "still here" |
| 5 | 1 byte | the end, and why: `o` off, `t` needs a touch, `u` in use, `s` stopped here, `h` too hot, `f` failed. Then `close` |

What the PC says, one byte each; skip any other:

| Byte | |
| --- | --- |
| `a` | it has taken one picture |
| `k` | it needs a picture that stands on its own |
| `p` | still here |
| `u` | another lens, another size, or both. Ask `cameraUse(handle)`: the same answer as of `cameraStart`, as it is now, with the zoom. Send `kind` 3, then a picture that stands on its own. The connection stays. It may be what is sent already: then nothing is to be done |
| `v` | only `zoom`, `x` or `y` is another. Ask `cameraUse(handle)` and change the part that is sent, in the running camera: no new size, no new picture that stands on its own, no `kind` 3. At most 20 times a second. Several `v` in one answer: ask once |
| `s` | not wanted any more. Close the camera; the next call gives `null` |

Rules:

- **Something at least every 500 ms**: when there is no picture, `kind` 4. That also fetches what the
  PC has said. 4 seconds without a word from the other side, and either side ends the connection.
- **Few pictures on the way**: those sent and not yet answered with `a`, at most `fps * 2 / 5` and
  never fewer than 4, so 12 at 30 pictures a second. When there are as many, leave pictures out, and
  go on with one that stands on its own. So a slow network means fewer pictures and not a growing
  delay.
- The phone never turns a picture. It says `turn`, and the PC does it.
- When the encoder's size changes (heat, or `u`), the next picture stands on its own and has the new SPS.

## No video: `cameraNo(handle, call, why)`

`why` is one of these; any other word is `{"error":"invalid"}`. `ok` is `null`, and the connection goes
on.

| `why` | |
| --- | --- |
| `off` | the switch on the phone is off |
| `touch` | Android wants the person to tap a notice first |
| `in_use` | another app has the camera |
| `stopped` | the person pressed Stop. Stays so until the next call |
| `too_hot` | |
| `failed` | it did not start |

The call stands after that. When the reason is over (the notice was tapped, the camera is free), the
phone simply comes with `cameraStart` for the same call.

## What ends it

| | |
| --- | --- |
| the app on the PC lets go | `s` on the video connection, and `call` 0 in the wait, whichever comes first |
| the switch on the PC goes off | the same |
| Stop, or the switch, on the phone | `kind` 5 with the reason, then `close` |
| the phone is removed on the PC | the connection is shut: `null` |
| the network is gone | `null` after 4 seconds at most. Dial again while the call stands |
| another phone was chosen | `s`, and `call` 0 in the wait |
| `cut` | at once, from any thread, without a word to the PC |

## What it costs while no app uses the camera

Nothing beyond the one connection that waits already: nobody polls, nothing is sent, the phone's
camera is closed. Only while a phone sends does the PC look every 50 ms whether it has something to
say.

## For the PC's side

The server of `tether-link` does the connections; the PC app gives it a `Handler`:

| | |
| --- | --- |
| `state().camera` | `None`: cannot. `Some(false)`: the switch is off. `Some(true)`: on |
| `wait_all(phone, ask, timeout, gone)` | blocks until there is something of all that the phone waits for. `ask.camera.news(call)` says whether that is news for it, with the call that stands *for this phone*: `CameraCall::new(number, info)`. `ask.away`: not at home, never called. `gone()`: the phone has closed this wait; ask it only while a call stands, since each time is a look at the socket. The default body serves ringing and the pause, without a camera |
| `camera(phone, call)` | the video is offered. `Ok((info, sink))` with `info` from `CameraPhones::info(phone, app)`, `app` being the height the app has opened; or `Off`, `Taken`, `Gone`. **The switch on the PC must be looked at here**: the link itself looks only whether the phone is paired and at home, and that `call` is not 0 |
| `camera_chosen(phone)` | `CameraPhones::chosen_for(phone)`. The link adds the name from the list of paired phones |
| `camera_front(phone)`, `camera_side(phone, front)` | `CameraPhones::front` and `use_side` |
| `camera_no(phone, call, why)` | no video for that call. It may be an old one: then nothing |

- `CameraSink::take` gets every packet but a beat, from the connection's own thread. It may wait for
  room, well below 4 seconds: then the answer `a` comes late and the phone sends fewer pictures.
  `false`: not wanted any more.
- `CameraSink::say` is asked at least every 50 ms for bytes for the phone. `None`: not wanted any more, the
  phone hears "stop". Keep a `Told` in the sink and say what its `say(info, now)` gives for what
  `CameraPhones::info` is now. So every change is one thing, whoever made it and whatever it was, and a
  drag is told at most every 50 ms, always with the newest place. A `WANT_KEY` is a byte of its own.
- The sink is dropped when the connection is over, however it ended. An older connection may end after
  a newer one has begun: its end must not touch the newer one.
- `CameraPhones` keeps which phone is the chosen one, and what is chosen for each. `comes` when a wait
  begins (not for one that is away), `goes` when it ends, `pick` from the settings page, `forget` when one
  is removed; `use_lens`, `use_height`, `use_side` (Flip: `use_side(phone, !front)`), `use_auto`. An id or a size that
  the device has not told of changes nothing. When one of these gives `true`, save `kept` in the settings,
  for `new` at the next start. `chosen` is the phone to call.
- `list(paired, using, now)` is for the settings page: `name`, `chosen`, and `stands`: `Ready`; `InUse`, for
  the one given as `using`; `Off`, on the device; `Away`, not at home or switched off; `Cannot`, an older
  Tether on it, or no lens. `device` is `None` until it has spoken of a camera once, and then also there
  while it is away: `tablet`, `lenses`, `lens()` the one in use, `height(lens)` the quality of each. Offer
  what is both in `HEIGHTS` and in `sizes`.
- Zoom and place: `view(phone)` and `look(phone, view)`, for the lens in use; `look` keeps within what the
  lens can. Nothing of it is saved. Call `off()` when the last app lets go. While the picture is dragged:
  `look(phone, begun.dragged(right, down, turn, mirrored))`, `begun` being the view when the pointer went
  down and `right`, `down` all of the way since then, in widths and heights of the picture as it is seen.
  `turn` is that of the phone's last `Look`.
- For the page and the popup: `device.lens()` has `least`, `most` and `moves` (moving is offered only then);
  `device.can_auto()` whether there is a switch "by itself", `device.auto` whether it is on. Leave lenses
  with `kind` `Auto` out of the buttons. **The person is always shown the total** (3x lens zoomed 2x: 6x):
  `lens.total(view.zoom)`, the ends of the slider `lens.total(lens.least)` and `lens.total(lens.most)`, and
  back from a total `lens.zoom_for(total)`.
- `stands(now)` is the same for the chosen one alone, `None` while none is chosen, and `device(phone)` has
  `tablet`: for the words in the picture, such as "Phone not reachable" or "Tablet not reachable".
- When the choice changes while a call stands, the call gets a **new number**: the phone of before may be
  chosen again at once, and has heard the old one. The sink of the old connection says "not wanted".
- "At home" means that the phone waits. One that vanished without a word still counts for as long as its
  wait lasts, two minutes at most, unless `gone` is asked.
- Call numbers count up over restarts too: the time in milliseconds, or one more than the last.

`crates/tether-link/examples/fake-pc-camera/camera.rs` is all of this in small.

**The sizes apps are offered** (`tether_frames::Size`): NV12 in 1280x720 first, then 640x360, 960x540,
1920x1080, 2560x1440, 3840x2160; YUY2 up to 1920x1080. `Size::most(quality, card)` is the largest of them
and the only place with that rule: not above the quality the person chose for the lens in use, 1280x720
always, and 4K only if a graphics card decodes. It is given to `Device::make`. When it becomes another one,
drop the `Device` and make it again, but only while no app uses the camera (one that does would lose it),
else when the last one lets go. So an app sees a higher quality when it opens the camera again. The phone
is told of none of this: it gets the size to send.

## The pretend PC

`cargo run -p tether-link --example fake-pc -- <address> <folder>` wants the phone's camera while
there is a file `camera-call` in the folder (with a number in it: an app that has opened so many lines), and writes to `camera.log` what comes. The other files
are described at its top.

## On the wire

- `State.camera`, `State.camera_chosen` and `State.camera_front`, as above; `wait` has the optional field `camera` both ways:
  `{"type":"wait","secs":60,"seen":0,"camera":{"on":true,"seen":0}}` →
  `{"type":"wait","ring":null,"paused":null,"camera":{"call":7,"width":1280,"height":720,"fps":30,"lens":"0"}}`.
  The phone adds `"lenses":[…]`, and a tablet `"tablet":true`. Without `camera` both are letter for letter what they were.
- `{"type":"camera","call":7}` → `{"type":"camera","info":{"lens":"0","width":1280,"height":720,"fps":30,"bitrate":4000000,"zoom":100,"x":0,"y":0}}`
  or `{"type":"no_camera","why":"gone"}` (`off`, `taken`, `home`, `gone`).
- `{"type":"camera_side","front":true}` → `{"type":"state","state":{…}}`.
- `{"type":"camera_no","call":7,"why":"in_use"}` → `{"type":"noted"}`.
- After `camera` is answered with `camera`, the connection carries no messages any more. Phone to PC:
  4 bytes of length (big-endian), 1 byte of kind, the body. PC to phone: single bytes;
  after `u` and `v` 1 byte of length and the `info` as JSON, which `cameraSwap` takes out and `cameraUse` gives.
- Every length is compared with what the kind allows before anything is kept. Anything else ends the
  connection.
- The link itself, not the app behind it, refuses what does not come from the home network, and does
  not pass on a call to a phone that is away or has its switch off.
- A word the other side does not know: `why` of the phone reads as `failed`, `why` of the PC as `gone`.

## What may still change

Nothing here is meant to change. Messages only get more: a new field, a new word, never a changed or a
missing one.
