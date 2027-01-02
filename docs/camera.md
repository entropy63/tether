# The phone as the PC's camera

An app on the PC opens the camera "Tether phone camera", the PC calls a phone, and the phone sends
its video until the app lets go. Over the normal Tether link (TLS, paired devices only), at home
only. Same JSON envelopes as the rest of `tether-link`; the phone asks, the PC answers.

**Off until it is switched on at both ends.** With the switch off on the phone the PC does not call
it; with the switch off on the PC it calls nobody and takes no video. Of the picture only what the person
photographs or records is kept, on the PC, in the folders they chose, and nothing on the phone. Nothing of it is
written to a log, neither here nor there: a log says how many bytes, and why it ended.

The person can also turn the camera on by hand on the PC, with no app. For the phone that is the same
call. See "On by hand" and "Recording" in `camera-page.md`.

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
external fun cameraPhoto(handle: Long): String
external fun cameraSendPhoto(handle: Long, call: Long, photo: Long, jpeg: ByteArray): String
external fun cameraSide(handle: Long, front: Boolean): String
external fun cameraNo(handle: Long, call: Long, why: String): String
```

Those that give a `String` give `{"ok": …}` or `{"error": "<code>"}` as every call does.

| Call | Connection | Asked when |
| --- | --- | --- |
| `waitAll` | the one that waits to be called (`RingLoop`) | instead of `waitRing` and `waitWatching`, when `state.camera` or `state.downloads` is not `null` |
| `cameraStart`, then `cameraSwap` | one of its own for each call, opened **at home only** (`open` with `home` true, `away` false and `typed` empty, on Wi-Fi) | after a call, once the camera may be opened |
| `cameraUse` | the one of `cameraSwap` | after `cameraSwap` has given `u` or `v`. Asks nobody, answers at once |
| `cameraPhoto` | the one of `cameraSwap` | after `cameraSwap` has given `f`. Asks nobody, answers at once |
| `cameraSendPhoto` | one of its own for each photo, opened at home only, as for `cameraStart` | once the photo is taken |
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
| `camera` | the switch: 0 off, 1 on; **a tablet adds 2**, so 2 off, 3 on. What it can do besides is added too, see "What a phone can do besides": 4 photos, 8 times, 16 sound, 32 mute. -1: not said, for a PC without `state.camera` |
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

## What a phone can do besides

`"can":["photo","times","sound"]` in the phone's wait, next to its lenses, each word only if it is so. The PC asks
for none of it otherwise: **an older phone takes every byte it does not know for a word of its own, and an older
PC ends the connection on a `kind` it does not know.** So both stay, letter for letter, what they were to each other.

| | |
| --- | --- |
| `photo` | it understands the word `f`: see "A photo" |
| `times` | it understands `"times":true`, and then sends `kind` 6 in front of each picture. The PC asks for it always, since a few bytes are cheaper than a change when a recording begins |
| `sound` | it understands `"sound":true`, and then sends `kind` 7 all the time: the switch "Microphone for recordings" is on there, and Android allows it |
| `mute` | it understands that too, but the switch is off there, or Android does not allow it. The person can change that on the phone |

Neither `sound` nor `mute`: an older phone, which has to be updated first. When the person changes it, the phone's
wait ends and begins anew with the other word, also in the middle of a video.

The PC does not keep it: `CameraPhones::can(phone)` is what it said in its last wait, nothing before the first one.

## Lens and size

**The phone tells what it has, the PC keeps what is chosen, and says what to send.** In `lenses`:

```json
[{"id":"1","front":true,"kind":"front","zoom":100,"most":400,"moves":true,"sizes":[360,540,720,1080]},
 {"id":"0","front":false,"kind":"main","zoom":100,"most":800,"moves":true,"sizes":[360,720,1080,2160],
  "rates":[{"fps":15,"most":2160},{"fps":24,"most":2160},{"fps":30,"most":2160},{"fps":60,"most":1080}]},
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
| `rates` | pictures a second at which the lens can be **held**, in any light: of 15, 24, 30 and 60 those with an Android range from n to n. `most` is the height of the largest picture for it; at 60 both the camera and the encoder must manage that size 60 times a second, and it is 1080 at the most. Missing: an app up to 0.16, see below |

- **`auto` is not one lens but all of a side together**: the phone goes over from one to the next by itself
  while it zooms, as its own camera app does. One for each side that can, with an `id` of its own, other
  than that of any real lens even if Android opens the same camera for both. `zoom` 100, and `least` to
  `most` is the one zoom across them all, from 20 to 3000. It never moves. The PC opens it like any lens.
- Only lenses that Android lets the app open. At most 8 lenses and 12 sizes each: of more, the first 8
  and the smallest 12 count. A size that is not a multiple of 18 from 360 to 4320, a lens without a
  size and a second one with the same `id` are left out.
- With no lens in it the phone is not called.
- Of `rates`, another number, a `most` below the smallest size and a second one with the same number are
  left out.
- It goes with every wait, about 500 bytes (1,500 with `rates`) every two minutes, so there is no "tell me again" after a
  restart of either side.

**Chosen on the PC**, for each device: the side, the lens last used on each side, and the quality and the
pictures a second of each lens. At first the front, its main lens, 720, 30. The phone's own "Front / Back" is the same value: the last
change counts.

- To show it: `state.camera_front`. To change it: `cameraSide(handle, front)`, which gives the state
  after that, as `state` does. A phone that has no lens on that side stays where it is.
- Changed while the PC cannot be reached: keep it, show it, and tell it once the PC is there again.
- Flip on the phone is `cameraSide` with the other side. The phone need not do anything more: the PC
  says `u` on the video connection, as for a change on the PC.

**Pictures a second**: 15, 24, 30 or 60, each held whatever the light is, or "Auto", which is 30 in good
light and as few as the camera goes down to in a dim room, for a brighter picture.

- Auto is `"fps":30` without `steady`, as always before: Android's range up to 30 that begins lowest. A
  number is that `fps` with `"steady":true`: the range from n to n.
- 60 is for smaller pictures only. Choosing it makes the quality the best one it can have; choosing a
  higher quality later makes it 30 again. `CameraPhones` sees to both.
- **An app up to 0.16** tells no `rates`. It throws away what has another `fps` than 30, so it is asked for
  30 without `steady`, as before, and the person has nothing to choose. **A PC up to 0.19** does not read
  `rates` and asks a new phone for 30 without `steady`.
- A phone that is hot sends 15 if more were asked for.
- **60 that Android does not list.** The Galaxy S23 Ultra lists 30 at the most, yet its main camera gives 59.6 a
  second in an ordinary session that is asked for 60 to 60 (30 to 60 stays at 33). So a lens tells 60 when the
  range is listed, or when the camera behind it has a "constrained high speed" session of that size: its sensor is
  then fast enough. Such a session itself is never used.
- That is no promise of Android, so the phone counts (`RateCheck`): from two seconds after the first picture on,
  for three seconds. Under 50 a second, or if Android refuses the session, it goes on at 30 in the same call over
  the same line, keeps in its settings that this lens does not do 60, and tells its lenses anew; the PC then offers
  60 no more for it. It is tried again after an update of Android. A warm phone slows down by itself: it goes to 30
  too, but keeps nothing. The dark is no reason: at 60 a picture is exposed for 16.7 ms at the most.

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

Send this lens in this size, `fps` times a second; with `"steady":true` also in dim light. Should it not open,
take the main one on that side, and the nearest smaller size. `"times":true` and `"sound":true`: see "What a phone can
do besides"; left out otherwise. `bitrate` is the most the video may use, in bits a second:

| 360 | 540 | 720 | 1080 | 1440 | 2160 |
| --- | --- | --- | --- | --- | --- |
| 1,000,000 | 2,000,000 | 4,000,000 | 8,000,000 | 14,000,000 | 28,000,000 |

That is for 30 a second and for Auto. 15 have 60 % of it, 24 have 85 % and 60 have 150 %: the fewer pictures, the
more for each, since more has moved from one to the next. The phone has the same table for the time before the
PC has answered: with another one it would open its camera twice.

From here on the handle takes only `cameraSwap`, `cameraUse`, `cameraPhoto`, `cut` and `close`.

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
| 6 | 8 bytes | when the **next** picture was taken, in microseconds of the phone's clock, big-endian. Only while `times` is true; otherwise the link leaves it out. It goes out together with that picture |
| 7 | 8 bytes, then up to 8 KiB | sound: see "The phone's sound". Only while `sound` is true; otherwise the link leaves it out |
| 8 | 8 bytes, then 1 byte | there is no photo of this number, and why: `b` one is being taken already, `f` the camera would not or not in time, `l` it was taken and could not be sent. Any other word counts as `f` |

What the PC says, one byte each; skip any other:

| Byte | |
| --- | --- |
| `a` | it has taken one picture |
| `k` | it needs a picture that stands on its own |
| `p` | still here |
| `u` | another lens, another size, or both. Ask `cameraUse(handle)`: the same answer as of `cameraStart`, as it is now, with the zoom. Send `kind` 3, then a picture that stands on its own. The connection stays. It may be what is sent already: then nothing is to be done |
| `f` | take a photo. Ask `cameraPhoto(handle)`: see "A photo" |
| `v` | only `zoom`, `x`, `y`, `times` or `sound` is another. Ask `cameraUse(handle)` and change the part that is sent, in the running camera: no new size, no new picture that stands on its own, no `kind` 3. At most 20 times a second. Several `v` in one answer: ask once |
| `s` | not wanted any more. Close the camera; the next call gives `null` |

Rules:

- **Something at least every 500 ms**: when there is no picture, `kind` 4. That also fetches what the
  PC has said. 4 seconds without a word from the other side, and either side ends the connection.
- **Few pictures on the way**: those sent and not yet answered with `a`, at most `fps * 2 / 5` and
  never fewer than 4, so 12 at 30 pictures a second, 6 at 15 and 24 at 60. When there are as many, leave pictures out, and
  go on with one that stands on its own. So a slow network means fewer pictures and not a growing
  delay.
- The phone never turns a picture. It says `turn`, and the PC does it.
- When the encoder's size changes (heat, or `u`), the next picture stands on its own and has the new SPS.

## The phone's sound

While the PC records and wants the sound of the phone, its `CameraInfo` says `"sound":true` (only to a phone that
says `sound`). The phone hears `v`, or has it with `cameraStart`, and turns its microphone on; `"sound":false`
turns it off. One `kind` 7 is one frame of AAC, 1024 samples, so some 47 a second and 340 bytes each:

| Bytes of the body | |
| --- | --- |
| 0 to 7 | when the first of its samples was heard, in microseconds, big-endian |
| 8 to the end | the frame: AAC LC, 48 kHz, mono, 128 kbit/s, without ADTS. What a decoder needs besides is always the same and not sent: `11 88` (AudioSpecificConfig) |

- **The clock is that of `kind` 6**: the phone's `System.nanoTime()`, which stands still while the phone sleeps. It has
  nothing to do with the time of day or with the PC's clock. Android also lets a camera count by the clock that goes on
  in sleep; the phone looks which one it is and converts it (`Stamps`).
- It is when the first of the 1024 samples that went **into** the encoder was heard. An AAC encoder holds some back, so
  what a decoder makes of the frame lies 1024 to 2048 samples (21 to 43 ms) later than that. The phone takes nothing
  off for it; the PC does.
- Times only go up. From one frame to the next it is 21,333 µs, give or take a little: the phone follows what
  Android says of the microphone slowly. A larger step is a gap, and there was no sound in it.
- **Without a frame (8 bytes only)**: from this time on there is no sound, until the next frame that has one. That is
  said at once when sound is wanted and may not be, when a call or another app takes the microphone, and when the
  microphone or the encoder fails. The phone tries again every 5 seconds. The video goes on.
- Sound goes beside the pictures, not in their order: a picture takes longer through the camera and its encoder, so a
  sound of the same moment is there some 50 to 150 ms before it. It is not counted with `a`. While the network takes
  nothing some 3 seconds of it are kept.

## A photo

The PC asks with `f` on the video's connection, and never for a second one before the first is there, has failed or
20 seconds are over. `cameraPhoto(handle)` gives the number, once:

```json
{"ok":{"photo":3,"call":1798812000123}}
{"ok":null}
```

The phone takes a whole picture of the lens in use, 4:3 as the sensor has it, as zoomed and moved as the video is
then, and sends it with `cameraSendPhoto`. That waits until the PC has written it, or nothing has moved for 20 seconds.
`{"ok":null}`: kept. The handle is gone after any answer.

| `error` | |
| --- | --- |
| `camera_gone` | the PC did not ask for that number, or waits for it no more |
| `camera_home`, `camera_off` | as of `cameraStart` |
| `photo_space`, `photo_disk` | the PC's disk is full, or the folder could not be written to. The person is told there |
| `unreachable` | it broke off. `kind` 8 with `l` over the video's connection, so that the PC need not wait |
| `invalid` | more than 64 MiB, or a number below 0 |

- No photo after all: `kind` 8, over the video's connection.
- It has a connection of its own because a few megabytes would hold the video up. While the camera runs, the phone
  keeps little of it on its way (`Flow` in `files.rs`).
- **Never a half file**: the PC writes `….jpg.part`, and only the whole photo gets its name.

### How the phone takes it

`Photo.kt` has the rules, `CameraEye` the sessions, `CameraRunner` the order of it all. The camera has an output for
photos only for the moment of one; it is never closed for it. The ways, the first that Android does not refuse:

| | when | |
| --- | --- | --- |
| **beside** | 30 a second, up to 1080 lines, not cut, not a lens behind another: promised by Android. Otherwise only if `isSessionConfigurationSupported` says yes | one session for the video and the photo: the video goes on, with a short break before and after |
| **alone** | everything else, and after "beside" was refused | the photo, and a small picture nobody sees for light and focus. The video stands still meanwhile |

- The largest 4:3 JPEG that Android lists for this lens (`behind`: of the camera behind, with
  `setPhysicalCameraId`, or it would be of another lens), quality 97. No place in it; the time is in the file's name.
- It is taken as soon as light and focus have settled, after a second at the latest.
- Zoomed in the middle, or on a camera that moves by itself: the camera gives the part. Cut by Tether: the photo is taken
  whole, and the phone cuts it with `BitmapRegionDecoder`, so it has fewer pixels. Either way it has the shape of the
  sensor: as wide as the video, with more above and below.
- **Whatever goes wrong, the video's session is made again.** The photo has 6 s, the session after it 3 s. If no picture
  comes after that, the same lens is opened anew, once, as after any failure of the camera.
- Meanwhile nothing is learnt: the count for 60 starts anew, a lens is not marked as one that does not cut, and the PC
  lets the picture stand still for 3 s before it says "Reconnecting".
- During a change between zooming and cutting, and before the first picture of a new lens, it waits. Another lens, size or
  rate that comes while it is taken ends it with `f`. Parts that are dragged to meanwhile come after it.

### The photo's trial

What Android refuses only a real phone shows. `./gradlew :app:assembleDebug -PphotoTrial=true` makes an app of its own,
"Photo test" (`app.tether.phone.phototest`), which can be there beside Tether. It uses the classes above without a PC and
takes one photo for each lens in each kind of session: 1080 at 30 and 60, 4K, zoomed, moved. Photos and `table.txt` are in
`/sdcard/Android/data/app.tether.phone.phototest/files/photos`. In Tether itself the steps of each photo are in the
camera's record (`adb shell dumpsys activity service CameraService`): "photo asked", "photo beside 4000x3000",
"picture", "photo over", each with its time.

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

## The preview in the PC's popup

It shows what the app gets, 640x360, as often as the video comes, up to 60 a second and never more than the
screen shows; the newest picture only, so nothing is ever waiting. It is made by the second process that
decodes, and only while the popup's camera view is open: a second after the last question it stops by itself.
The phone is asked for nothing and hears nothing of it. How the page asks is in `camera-page.md`.

On it stands how many pictures a second really arrive from the phone, and in what size: `CameraRoom::rate`. Every
`kind` 1 and 2 of the connection that counts is one, by the time it came, over two seconds; a new connection begins
anew. The size is that of the decoded video. So a slow network, a phone that is warm, and a camera that gives fewer
pictures in the dark are all seen there.

## For the PC's side

The server of `tether-link` does the connections; the PC app gives it a `Handler`:

| | |
| --- | --- |
| `state().camera` | `None`: cannot. `Some(false)`: the switch is off. `Some(true)`: on |
| `wait_all(phone, ask, timeout, gone)` | blocks until there is something of all that the phone waits for. `ask.camera.news(call)` says whether that is news for it, with the call that stands *for this phone*: `CameraCall::new(number, info)`. `ask.away`: not at home, never called. `gone()`: the phone has closed this wait; ask it only while a call stands, since each time is a look at the socket. The default body serves ringing and the pause, without a camera |
| `camera(phone, call)` | the video is offered. `Ok((info, sink))` with `info` from `CameraPhones::info(phone, app, fps)`, `app` being the height the app has opened and `fps` the most pictures a second it takes; or `Off`, `Taken`, `Gone`. **The switch on the PC must be looked at here**: the link itself looks only whether the phone is paired and at home, and that `call` is not 0 |
| `camera_chosen(phone)` | `CameraPhones::chosen_for(phone)`. The link adds the name from the list of paired phones |
| `camera_front(phone)`, `camera_side(phone, front)` | `CameraPhones::front` and `use_side` |
| `camera_no(phone, call, why)` | no video for that call. It may be an old one: then nothing |
| `camera_photo(phone, call, photo, total)` | a photo is offered. `Ok(sink)` only for the number that was asked for, and only once. The link itself refuses what is not from home, has no bytes or more than 64 MiB. `sink.piece` gets it in order, `sink.keep` when it is whole; dropped before that, it broke off |

- `CameraSink::take` gets every packet but a beat, from the connection's own thread. `Packet::Time` belongs to the
  picture after it, which may be missing. It may wait for
  room, well below 4 seconds: then the answer `a` comes late and the phone sends fewer pictures.
  `false`: not wanted any more.
- `CameraSink::say` is asked at least every 50 ms for bytes for the phone. `None`: not wanted any more, the
  phone hears "stop". Keep a `Told` in the sink and say what its `say(info, now)` gives for what
  `CameraPhones::info` is now. So every change is one thing, whoever made it and whatever it was, and a
  drag is told at most every 50 ms, always with the newest place. A `WANT_KEY` is a byte of its own.
- **The photo on the PC** (`tether-control`, `camera/photo.rs`): `CameraRoom::photo(&self, folder: &Path) ->
  Result<Saved, NoPhoto>` blocks until it lies in `folder` or has failed, so call it where waiting does no harm.
  `Saved { path, thumb }`: `thumb` is a small upright JPEG. `NoPhoto` as text is a whole sentence for the page. A second
  press meanwhile is `NoPhoto::Busy` at once. `CameraRoom::can_photo() -> Option<bool>`: `Some(false)` is an older
  Tether on the phone.
- The sink is dropped when the connection is over, however it ended. An older connection may end after
  a newer one has begun: its end must not touch the newer one.
- `CameraPhones` keeps which phone is the chosen one, and what is chosen for each. `comes` when a wait
  begins (not for one that is away), `goes` when it ends, `pick` from the settings page, `forget` when one
  is removed; `use_lens`, `use_height`, `use_rate` (0 is Auto), `use_side` (Flip: `use_side(phone, !front)`), `use_auto`.
  An id, a size or a rate that the device has not told of changes nothing. When one of these gives `true`, save `kept` in the settings,
  for `new` at the next start. `chosen` is the phone to call.
- `list(paired, using, now)` is for the settings page: `name`, `chosen`, and `stands`: `Ready`; `InUse`, for
  the one given as `using`; `Off`, on the device; `Away`, not at home or switched off; `Cannot`, an older
  Tether on it, or no lens. `device` is `None` until it has spoken of a camera once, and then also there
  while it is away: `tablet`, `lenses`, `lens()` the one in use, `height(lens)` the quality of each and
  `rate(lens)` its pictures a second, `None` if there is nothing to choose. Offer what is both in `HEIGHTS` and
  in `sizes`.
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
always, and 4K only if a graphics card decodes. It is given to `Device::make` in an `Offer`. When that becomes another one,
drop the `Device` and make it again, but only while no app uses the camera (one that does would lose it),
else when the last one lets go. So an app sees a higher quality when it opens the camera again. The phone
is told of none of this: it gets the size to send.

**Apps are told 30 a second, unless 60 is chosen** (below). With fewer from the phone each picture is given again until there is a new
one (`tether_frames::Pace`). Counted in `crates/tether-frames/tests/rates.rs`, for apps that ask at once and
apps that ask 30 times a second:

| From the phone | Apps that ask at once: each stays | Apps that ask 30 times: each stays |
| --- | --- | --- |
| 15 | 66.7 ms (65 to 70 if pictures come up to 5 ms late) | the same |
| 24 | 57 and 27 ms in turn | 33 ms three times and then 67, as a film on a screen; 28 to 67 if they come late |
| 30 | 33.3 ms (31 to 37) | the same |

None is missed and none comes after a newer one. `CameraRoom::rate()` is what the person chose for the lens in
use, Auto counted as 30.

**60 pictures a second** (`Offer::fast`) are offered only while the person has chosen 60 for the lens in
use (`CameraRoom::rate`) and the camera part is version 2. Then each size up to 1920x1080 stands in the
list twice, with 60 and right after it with 30, since some apps refuse 60; larger ones with 30 only. Without
it the list is exactly the one above, all with 30. The phone is asked for the smaller of two numbers: what was
chosen, and the most that any app with the camera open takes. If one app takes 60 and another 30, the phone
sends 60 and the second one gets every second picture (`tether_frames::Thin`): all are decoded, since each
leans on the one before, and only the others are turned, read back and sent on.

60 is offered without a graphics card too. On the PC where it was measured the processor alone decodes
1920x1080 295 times a second (1280x720: 651), and at 60 a second it is at 42 % of one core (23 %), the longest
picture taking 12 of the 16.7 ms there are. With the card it is 2 % of a core. `camera-cost 60` says it for
another PC; a much slower one without a card was not tried.

## The versions of the camera part

Windows keeps the DLL loaded, so each version has a file of its own, `tether-camera-<version>.dll`
(`camera_files::VERSION`), and putting one in place needs the person's yes to Windows' question.

| Version | |
| --- | --- |
| 1 | 30 pictures a second |
| 2 | also 60, if Tether sets `ATTR_RATE` to 60. Without it, exactly as version 1 |

- **Tether never asks for it by itself.** With an older part in place (`camera_setup::installed()` says
  which) all goes on as before at 30, and the new attribute is not set. Only while 60 is chosen do the pages
  show "60 needs a small update of the camera part. Windows asks once." with a button "Update"
  (`Host::update`). A PC without any part gets the newest one with the question that it has anyway.
- The update copies the new file beside the old one, checks the copy, registers it and only then deletes the
  old one. If anything fails, the old one is registered again and its file was never touched. If Windows still
  has the old file loaded it stays, unused, until the camera is removed: that takes every version away.
- An app that has the camera open during the update keeps it. The camera is made anew when it lets go.
- The pipe between the two is the same (its own `VERSION` stays 1): the app's request always had room for the
  pictures a second, and only 60 is new in it. So part 2 works with a Tether that knows only 30, and part 1 with
  this one. But Tether 0.19.0 looks for part 1's file by its name: put back on a PC that has part 2, it
  says that the camera part is missing, and turning the switch off and on puts its own in place, with
  one question of Windows.
- For the next version: raise `camera_files::VERSION` and the first number in the DLL's `Cargo.toml`, and let
  whatever is new in it be asked for by an attribute that an older one does not see.

## The pretend PC

`cargo run -p tether-link --example fake-pc -- <address> <folder>` wants the phone's camera while
there is a file `camera-call` in the folder (with a number in it: an app that has opened so many lines), and writes to `camera.log` what comes. The other files
are described at its top.

## On the wire

- `State.camera`, `State.camera_chosen` and `State.camera_front`, as above; `wait` has the optional field `camera` both ways:
  `{"type":"wait","secs":60,"seen":0,"camera":{"on":true,"seen":0}}` →
  `{"type":"wait","ring":null,"paused":null,"camera":{"call":7,"width":1280,"height":720,"fps":30,"lens":"0"}}`.
  With `"steady":true` after `fps`, here and in `info` below, when the rate is to be held; left out otherwise.
  The phone adds `"lenses":[…]`, a tablet `"tablet":true`, and `"can":[…]` if it can do something besides. Without `camera` both are letter for letter what they were.
- `{"type":"camera","call":7}` → `{"type":"camera","info":{"lens":"0","width":1280,"height":720,"fps":30,"bitrate":4000000,"zoom":100,"x":0,"y":0}}`
  or `{"type":"no_camera","why":"gone"}` (`off`, `taken`, `home`, `gone`).
- `{"type":"camera_side","front":true}` → `{"type":"state","state":{…}}`.
- `{"type":"camera_no","call":7,"why":"in_use"}` → `{"type":"noted"}`.
- `{"type":"camera_photo","call":7,"photo":3,"total":5000000}` → `{"type":"files"}` or `{"type":"no_camera","why":"gone"}`.
  Then the frames of `files.rs` (`sync-protocol.md`, "Files"): the phone sends the photo as data of file 0, the PC says
  `{"has":524288}` now and then, and last `"kept"`, `{"no":"space"}` or `{"no":"disk"}`.
- After `camera` is answered with `camera`, the connection carries no messages any more. Phone to PC:
  4 bytes of length (big-endian), 1 byte of kind, the body. PC to phone: single bytes;
  after `u` and `v` 1 byte of length and the `info` as JSON, which `cameraSwap` takes out and `cameraUse` gives; after
  `f` the same with `{"photo":3,"call":7}`, which `cameraPhoto` gives.
- Every length is compared with what the kind allows before anything is kept. Anything else ends the
  connection.
- The link itself, not the app behind it, refuses what does not come from the home network, and does
  not pass on a call to a phone that is away or has its switch off.
- A word the other side does not know: `why` of the phone reads as `failed`, `why` of the PC as `gone`.

## What may still change

Nothing here is meant to change. Messages only get more: a new field, a new word, never a changed or a
missing one.
