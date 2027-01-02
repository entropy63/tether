# The camera and the PC's pages

What the page Camera in Settings and the popup near the clock ask the app for, and what they get. The
phone's side is in `camera.md`. Everything here goes through `invoke` as the other commands do. Names, ids
and numbers in the examples are made up.

## In short

- One answer, the **camera view**, is all there is to show. `camera_state` gives it, every command below
  gives the new one back, and `tray_state().camera` is the same one, so that the popup is drawn once.
- One event, **`camera`**, to the settings window and the popup, without content: ask `camera_state` again.
  It comes for everything but zoom and place.
- The code: `app/ui/camera-picture.js` is the picture with its zoom and dragging, once for each place;
  `app/ui/camera.js` is all else. Phones has one line that leads to the page.
- The settings window asks `camera_state` once when it starts, for the menu; after that only while the page is open.
- The app decides, the page shows: what is not in the view is not offered.
- A command that fails gives a sentence for the person, in plain English, as the other commands do. What
  was there before still holds.

## The camera view

```json
{
  "possible": true,
  "on": true,
  "installed": true,
  "busy": null,
  "problem": null,
  "note": null,
  "using": true,
  "hand": false,
  "app": true,
  "sees": null,
  "record": { "since": 1798926007000, "waits": false, "parts": 1, "sound": true },
  "saved": { "id": 3, "kind": "photo", "thumb": "data:image/jpeg;base64,..." },
  "cannot": { "photo": null, "record": null, "sound": null },
  "keep": { "photos": "Pictures\\Tether", "videos": "D:\\Films", "turned": "new", "sound": "phone", "mic": "Headset Microphone", "gone": [] },
  "reopen": false,
  "chosen": "5f0c…",
  "devices": [
    { "id": "5f0c…", "name": "My phone", "tablet": false, "stands": "on" },
    { "id": "a91b…", "name": "My tablet", "tablet": true, "stands": "ready" }
  ],
  "controls": {
    "front": false,
    "sides": ["front", "back"],
    "lenses": [
      { "id": "2", "zoom": 60 }, { "id": "0", "zoom": 100 }, { "id": "3", "zoom": 300 }, { "id": "4", "zoom": 1000 }
    ],
    "lens": "0",
    "qualities": [360, 540, 720, 1080, 1440, 2160],
    "quality": 720,
    "rates": [0, 15, 24, 30, 60],
    "rate": 30,
    "rate_most": null,
    "auto": false,
    "zoom": { "now": 240, "least": 100, "most": 800 },
    "moves": true,
    "part": { "x": 120, "y": 200, "w": 417, "h": 417, "upright": false }
  }
}
```

| Field | Meaning |
| --- | --- |
| `possible` | `false`: this Windows has no such cameras, or the build holds no camera part. Show nothing of the camera, in neither place. All else is then empty |
| `on` | the switch "Use a phone or tablet as a webcam" |
| `installed` | the camera part is in place. Also true with the switch off: then only "Remove the camera" is shown below it |
| `busy` | `null`, `"installing"` or `"removing"`: Windows may be asking the person. Lock the switch and "Remove" |
| `problem` | a sentence: the switch is on, but there is no camera for the PC's apps. `null`: all is well |
| `note` | a sentence that is no fault, for example what stays after removing, or why a recording ended by itself and how much of it is saved. Until the camera is turned on or off, the next recording, or the switch; zoom and the like leave it |
| `using` | the camera is on: `hand`, `app` or both, whether a picture comes or not |
| `hand` | the person turned it on. Only then there is "Turn off" |
| `app` | an app on the PC has it open. With `hand` too, "Turn off" takes nothing from the app |
| `record` | `null`, or the recording that runs. `since`: milliseconds since 1970 by the PC's clock, from its first picture (before that, from the press). `waits`: no picture comes, at the beginning or while the phone is away. `parts`: files so far, 0 before the first picture. `sound`: sound comes now |
| `saved` | the last photo or recording since Tether runs, or `null`. `id` is for `camera_show`; `kind` `"photo"` or `"video"`; `thumb` a small picture or `null`. Another `id`: something new was saved. More than one file at once (`parts`): the last one |
| `cannot` | for each a whole sentence. `photo`, `record`: why there is nothing to photograph or record, and what to do: its button is off. `null`: it can, or the picture may come at any moment. `sound`: why the chosen source gives no sound, or, during a recording, its own; **Record stays on**, it goes on without. `null`: nothing is known against it, or no sound is wanted |
| `keep` | the folders, as text to show and nothing else; `turned`: what happens when the phone is turned during a recording, `"new"` (next file) or `"same"` (it goes on and lies on its side); `sound`: where a recording has its sound from, `"phone"`, `"pc"` or `"none"`; `mic`: with `"pc"` what Windows calls the microphone that is chosen in it ("Headset Microphone"), as it was at most 3 seconds ago, `null`: there is none, and always with the others; `gone`: of `"photos"` and `"videos"` those whose chosen folder is not there now. Files go to `Pictures\Tether` and `Videos\Tether` meanwhile |
| `sees` | what that app, or with `hand` the preview, shows **in place of the video** now ("Connecting to your phone", "Reconnecting..."). `null` while `using`: it has the video. Always `null` while not `using` |
| `reopen` | (only with `app`) a higher quality was chosen than the app was offered: "The app sees it after you open the camera again". Goes away by itself |
| `update` | 60 pictures a second are chosen, but the camera part in place is one from before that can only do 30. All works, at 30. Show "60 needs a small update of the camera part. Windows asks once." and a button "Update" |
| `chosen` | the id of the device that is the camera, or `null`: none yet |
| `devices` | the paired ones that count, in the order of the page. One: nothing to choose. None: the switch may be on, and the page says what to do |
| `update` | `true`: 60 is chosen, and the camera part that is in place knows only 30. Shown below the rates: "60 needs a small update of the camera part. Windows asks once." with the button "Update". Missing: no |
| `controls` | what the chosen device can do. `null`: it has never said |

`stands` of a device, for the dot and the line beside it:

| | | |
| --- | --- | --- |
| `"on"` | green | its camera is on, for an app or by hand |
| `"ready"` | green | at home, its switch is on |
| `"off"` | grey | at home, its own switch is off: "Off on the tablet" |
| `"away"` | amber | "Not at home, or switched off" |
| `"old"` | grey | its Tether does not know the camera yet: update it there |

`controls`, always those of the device in `chosen`, also while it is away (they are kept and used when it is back):

| | |
| --- | --- |
| `front`, `sides` | the side in use, and those that it has. One side only: no buttons for it |
| `lenses` | of that side, the widest first. `zoom` in hundredths: 60 is "0.6x", 100 "1x". Fewer than two: no buttons |
| `lens` | the one to mark. While the phone changes the lens by itself: the one its zoom is in now, so from 3x on the 3x lens |
| `qualities`, `quality` | lines, only those that this lens has and this PC can show. 2160 is "4K" |
| `rates`, `rate` | "Frames per second": those at which this lens can be held, and 0 for "Auto", which slows down in a dim room for a brighter picture. Fewer than two: no row. Empty and `null`: the app on the phone is too old to choose |
| `rate_most` | lines, while 60 is chosen: "60 works up to 1080p." Else `null` |
| `auto` | "Switch lens by itself": on or off. `null`: this side cannot, so there is no switch |
| `zoom` | `null` while the camera is off. Else what the person sees, the **total** in hundredths (a 3x lens zoomed 2x is 600): `now`, and the ends of the slider. `least` = `most`: it cannot zoom |
| `moves` | the picture can be moved once it is zoomed in. `false` with `auto` false or `null`: "This phone zooms only into the middle". `false` with `auto` true: "Always the middle" |
| `part` | `null` as `zoom`. Else which part is seen of all that the lens sees, in thousandths of its width and height, as the person sees it: left, top, width, height. `w` 1000: all of it. `upright`: the device stands upright, so the whole is 9:16 and not 16:9 |

Nothing is mirrored: the picture is what the app on the PC gets.

## Commands

All give `Result<view, string>`. `device`, where there is one, is the `chosen` of the view the person saw: if another one is the
camera by then, nothing is changed and the view comes back as it is now.

| Command | |
| --- | --- |
| `camera_state()` | the view. Quick; asks nobody |
| `camera_switch({ on, install })` | the switch. On while not `installed`: **ask first** ("Windows will ask you to allow this once", Continue, Cancel), then send `install: true`; without it nothing is done and the answer is an error. May take as long as the person looks at Windows' question; `busy` says so to both pages. Refused there: an error, and the switch stays off |
| `camera_remove()` | switch off and take the camera part away. Ask first here too |
| `camera_update()` | the button "Update", and **nothing else ever calls it**: Windows asks. May take as long as `camera_switch`, with `busy` `"installing"`. Refused or failed: an error with the words to show, and the camera goes on at 30. Does nothing if there is nothing to update |
| `camera_choose({ id })` | this device is the camera from now on |
| `camera_side({ device, front })` | also for "Flip": `front: !controls.front`. It goes to the lens last used there |
| `camera_lens({ device, lens })` | with `auto` on, this goes to the zoom of that lens, and `auto` stays on |
| `camera_quality({ device, lines })` | for the lens in use; each keeps its own. Too large for 60: then `rate` is 30 after it |
| `camera_rate({ device, rate })` | pictures a second, one of `rates`, for the lens in use; each keeps its own. 60 with too high a quality: then `quality` is the best that can do it |
| `camera_update()` | the new camera part in place of the old one. Only after "Update" was pressed: Windows asks the person. The button is off until it answers |
| `camera_auto({ device, on })` | "Switch lens by itself". Kept for each device |
| `camera_zoom({ device, total })` | hundredths as in `zoom.now`; kept within its ends. What is in the middle of the picture stays there |
| `camera_move({ device, right, down, begin })` | the picture was dragged: see below |
| `camera_middle({ device })` | "To the middle". The zoom stays |
| `camera_picture({ after })` | the preview: see below |
| `camera_hand({ on })` | the camera on or off without an app: see "On by hand". An error while the switch is off |
| `camera_record({ on })` | see "Recording". On with the camera off: that goes on too. Off: answers when the file is there, or after 2 seconds; then `saved` comes with an event. An error: the sentence to show (disk almost full, folder not writable) |
| `camera_photo()` | answers when the photo is saved (`saved`) or has failed: the error is the sentence to show. Other commands go on meanwhile |
| `camera_keep({ turned, sound })` | `"new"` or `"same"`; `"phone"`, `"pc"` or `"none"`. One of them or both, for the next recording |
| `camera_folder_pick({ which })` | `"photos"` or `"videos"`: Windows' own box for a folder. Answers when it is closed; nothing chosen: nothing changes |
| `camera_folder({ which })` | opens the folder where things go now |
| `camera_show({ id })` | shows that file in its folder. An error: it is not there any more |

**A page never sends a path**, and never gets one that it may send back.

Zoom and place are forgotten when the camera goes off. They do nothing while it is off. While `record` is there,
`camera_choose`, `camera_quality` and `camera_rate` do nothing either.

## On by hand

The hand is one more user beside the apps: whoever comes second gets the same call and the same video, and the
camera goes off with the last one. Size and pictures a second are then those that were chosen, up to 60; an app
beside it gets its own.

- It calls at once (an app that may only be looking is waited for 0.3 seconds), and goes off at once.
- **It ends by itself**: 60 seconds after the last `camera_picture` if nothing is recorded, and after 60 seconds
  without video, whatever the reason.
- **Nothing is decoded while nobody looks.** With no app there, the first `camera_picture` starts a second process
  that makes previews and nothing else; it ends two seconds after the last one. The popup and the window may ask at
  the same time.
- The switch off, or Tether closed: it is off, and does not come back with the switch.

## Recording

The phone's video goes into an MP4 file as it comes, without being decoded or encoded again
(`tether-control/src/camera/record.rs`, the file itself in `mp4.rs`). So it costs next to nothing, with an app or
without one, and nobody has to look.

- `Recording 2027-01-02 21.40.07.mp4`, the next files `... part 2`. The same name there: ` (2)`; never written over.
- It begins with a picture that stands on its own, which the phone is asked for.
- It ends with Stop, "Turn off", the switch, Tether, the PC going to sleep, less than 500 MB on the disk, or 60
  seconds without a picture. Nothing else ends it: an app that closes leaves it to the hand. The PC does not go to
  sleep by itself meanwhile.
- **The size, the pictures a second and the device stay** as they were at the beginning, also if an app comes that
  takes more. Side, lens, zoom and place are free.

| While recording | In the file |
| --- | --- |
| another lens, the same encoding | goes on |
| another size or encoding | the next file |
| the phone turned for a second | the next file, or with `"same"` nothing |
| the connection breaks | the last picture stands still until it is back |
| 3.9 GB on a FAT disk | the next file |

- **Sound** is a track beside the pictures: AAC, 48 kHz, one channel, 128 kbit/s. From the phone it comes encoded
  (`kind` 7 in `camera.md`), and is asked for only while it is recorded. The PC's microphone is the one chosen in
  Windows (`tether-win/src/camera/mic.rs`). It is open from Record to Stop and never otherwise.
  - Nothing that happens to the sound ends a recording. Where there is none there is silence, and it is tried again:
    `cannot.sound` says why, `record.sound` whether it comes. A film in which nobody was ever heard has no track for it.
  - The phone's sound has the same clock as its pictures. The PC's microphone has another one: a picture is taken to be
    as old as the shortest way any had, and `PICTURE_LATE` (`sound.rs`) is what even that one takes. What two clocks
    go apart is put right 2 ms at a time, where it is quiet.
  - `PICTURE_LATE` and `PHONE_LATE` (the phone's encoder) are estimates until somebody has clapped before the camera.
- **A slow disk is never felt in a call.** The pictures go into a queue of 8 MB with a thread of its own. Is it
  full, pictures are left out up to the next one that stands on its own.
- **Nothing is lost with a crash but the last second.** While it grows the file is called `....part.mp4` and consists
  of pieces of a second, each of them written through to the disk; it plays as it is. At the end one table of
  everything goes behind them, and 16 bytes at the front make one box of all that came before: an ordinary file,
  and nothing was copied. What a crash has left gets its end and its name the next time Tether starts.

### Dragging and keys

`right` and `down` are **all of the way since the pointer went down**, in parts of the width and height of
the preview (0.25: a quarter of its width; less than 0: to the left, up). The first one of a drag has `begin: true`
and may have a way already. The app does the rest: that the picture stays under the pointer also when the
device stands upright, and that it stops at the edges.

An arrow key is a drag of its own: `begin: true` with a way of 0.1. Arrow right shows what is further right,
so it is `right: -0.1`.

Have **one command in flight**: send the next place when the answer is there, and then only the newest. The
order is kept that way, and the phone hears of at most 20 a second anyway. The same for the slider. The last
one must always be sent.

## The preview

`camera_picture({ after })` gives bytes (an `ArrayBuffer`), not JSON:

- 8 bytes, little-endian: the number of this picture (4), **how many pictures a second the phone sends** (2;
  65535: no video is seen now) and the lines of that video (2; 0: not known yet).
- then a JPEG of 640x360. Make a `Blob` of it, or `createImageBitmap`. Not there: no new one for a second. The
  8 bytes count all the same, so the rate goes on being right when no picture comes, and nobody has to ask for it.
- Ask with the number the next time. The first time: 0.
- Or **nothing at all** (length 0): the camera is off.

The command waits until there is one, and answers at once if one has come since `after`: always the newest, those in
between are left out. While somebody asks, one is made of every picture of the video, up to 60 a second
(`MOST_A_SECOND` in `crates/tether-win/src/camera/preview.rs`). So the page asks, draws, waits for the next
`requestAnimationFrame`, and asks again: never more than its screen shows. Ask only while the camera view of the
popup or the page is open and shows, and `using` is true; stop, and a second later at most nothing more is made. Two
pages may ask at once. Zoom and place are commands of their own and do not wait for a picture.

It is the picture that the app gets, with the words and black edges where it has them. So no words of `sees` are
to be drawn on it. Nothing of it is saved or logged.

### The rate on the picture

"720p  26 fps": what arrives from the phone, not how many previews are drawn, nor what was chosen. Counted over the
last two seconds, from half a second after the first picture of a connection; written once a second. It is there
while the app sees the video, and gone with `sees`, without `using`, and with 65535; "0 fps" is said only while the
video is to be there and nothing comes. It stands above left, which nothing else uses; with large text without the
size, and with the largest below right. It takes no clicks and does not fade. A screen reader gets it as part of the
picture's description, never by itself, and not anew while the picture has the focus.

## By hand

- "Turn on camera", then Photo, Record and Turn off: in the popup below the picture, on the page beside it. The same code
  (`byHand` in `camera.js`), so both say the same. While only an app uses the camera there is no "Turn off".
- The time of a recording is written once a second, by the page and only while it is seen. A screen reader does not get
  it each second: the button is called "Stop recording", and its description has the time as of when it was reached.
- The popup's line shows "Recording 03:12" and "Stop", also while the phone is away.
- The icon near the clock has a red dot and "Tether, recording 03:12" (`tray::set_recording`, called with `since` by
  `changed` in `app/src/camera.rs`).
- Turned on by hand, and no video to be had (`sees` and `cannot.photo`): no zoom and no moving, only the words.
- "Sound of recordings" on the page: three to choose from, fixed while it records. `cannot.sound` stands below it.
- While "PC's microphone" is chosen, `keep.mic` too: "Now: Headset Microphone, as chosen in Windows." `null`: "Windows has no
  microphone.", but only if `cannot.sound` says nothing. Missing: no line.
- It records, `record.sound` is false, and a source is chosen: a crossed-out microphone beside the time, in the popup
  and on the page. The sentence of `cannot.sound` comes up over the picture (on the page: below the button) under the
  pointer and the keyboard, and is in the description of the button. Not while `record.waits`: nothing is recorded then.
- All of the popup fits 656 pixels, which is a 1080p screen at 150 %. With a sentence below the buttons or a note above
  the picture, "Switch lens by itself" is without its explanation (a screen reader still has it). With a note, "An app on
  this PC uses it too" is in the description of the buttons only.

## Example answers

What is not shown is as in the full example above. What the app really says in each state is in
`app/ui-test/camera-answers.json`: a test writes it down, and the pages are tried with it.

| In the drawings | View |
| --- | --- |
| Off, as it is at first | `"on": false, "installed": false` |
| First time on | the same: the question is the page's own, until Continue. Then `"busy": "installing"` |
| Phone and tablet paired | `"on": true, "using": false`, devices `ready` and `off`, `controls.zoom` and `controls.part` `null` |
| The chosen one is in use | `"using": true`, its `stands` `"on"`: here is "Flip" |
| The tablet is chosen, but not at home | `"chosen"` is the tablet, its `stands` `"away"`, `controls` as it last said |
| Only one paired | one entry in `devices`; `chosen` is its id as soon as its own switch is on, `null` before |
| A tablet with one back lens | `"lenses": [{ "id": "0", "zoom": 100 }], "auto": null, "qualities": [360, 540, 720, 1080]` |
| Switched off later | `"on": false, "installed": true` |
| Popup: no Camera line | `on` is false, or no device `ready` or `on` |
| Popup: not in use | "Ready · My phone". Opened: lens and quality only, since `zoom` is `null` |
| Turned on by hand | `"using": true, "hand": true, "app": false` |
| An app uses it too | `"hand": true, "app": true`: "An app on this PC uses it too. Turn off leaves it on for the app." |
| Another app on the phone has the camera | `"hand": true, "sees": "Your phone's camera is in use"`, in `cannot` twice "Close that app on the phone. The picture then comes by itself." |
| Phone away | the device `"away"`, `"sees": "Phone not reachable"`, in `cannot` twice "The picture comes back with the phone. After a minute the camera turns off." |
| The connection breaks while recording | `"sees": "Reconnecting..."`, `record.waits` true: the page's own sentence below the buttons |
| Popup: in use | "On · My phone · 2.4x" from `zoom.now` |
| Opened, at 1x | `"zoom": {"now": 100, "least": 100, "most": 800}`, `part` all of it: "Zoom in to move it" |
| Zoomed in, and moved | the full example |
| Switch lens by itself is on | `"auto": true, "moves": false, "lens": "3", "zoom": {"now": 420, "least": 60, "most": 3000}` |
| A device that cannot move it | `"auto": null, "moves": false, "zoom": {"now": 200, "least": 100, "most": 400}` |
| The Wi-Fi dropped | `"using": true, "sees": "Reconnecting..."`; the device stays `"on"` |
| Higher quality during a call | `"reopen": true` |
| 60 a second | `"rate": 60, "rate_most": 1080, "quality": 1080`, with an older camera part also `"update": true` |
| Windows forbids cameras | `"problem": "Windows does not let apps use the camera. Check Settings > Privacy > Camera."` |
| The camera part was removed by another program | `"on": true, "installed": false, "problem": "The camera part is missing. Turn the switch off and on again."` |
