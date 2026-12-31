# The song that plays, with its picture

Both ways over the normal Tether link (TLS, paired devices only): the PC's song for the
phone's Home, the phone's song for the small window at the PC's clock. Same JSON envelopes
as the rest of `tether-link`; the phone always asks, the PC answers.

What somebody listens to is private. Neither side writes any of it to a disk or to its log.
A phone hears of it only while its Home is open, and Claude never does.

## Does the PC support it?

`State` gets `"song": true`. An older PC does not send it, which reads as `false`. **The
phone sends `song_wait`, `song_picture` and `previous_track` only when it is true**: an
older PC drops the connection on a request or command it does not know.

## A song

```json
{"title":"Evening Ferry","artist":"The Paper Boats","app":"Music","playing":true,
 "position_ms":84000,"length_ms":228000,"speed":100,"next":true,"previous":true,
 "picture":"9f2c51d07a3be846"}
```

- `position_ms` is where it is **when the message is sent**. The other side counts on from
  there by its own clock while `playing`, `speed` percent as fast as time. No message is sent
  just because time passes, and the two clocks need not agree.
- `length_ms` is missing for a radio station and whatever else has no end, `position_ms`
  when the player has no clock. Show no bar then.
- `next`, `previous`: the player can do that now. `app` may be empty.
- `picture` is the id of its picture, missing without one: the first 8 bytes of the SHA-256
  of the JPEG, as 16 hex digits. The same picture has the same id on both sides.
- Text is one line, at most 200 characters (`app` 64), without control characters and
  without marks that turn text around. Each side cleans it again when it arrives.
  A song without a title is called by its artist; without either there is no song.

## A picture

A JPEG of at most 100,000 bytes, its longer side at most 640 pixels. A message holds 64 KiB,
so it goes in parts of 45,000 bytes, in base64:

```json
{"id":"9f2c51d07a3be846","size":71234,"from":0,"data":"/9j/4AAQ..."}
```

Ask for the next one from where the last ended until `size` bytes are there. Whoever puts it
together checks that its id is the right one.

## PC to phone, while Home is open

```json
{"type":"song_wait","secs":10,"seen":0}
{"type":"song","now":{"rev":1798654403743,"song":{...}}}
```

`seen` is the last `rev`, 0 for none. The PC answers as soon as something else plays, it is
paused, or it jumps to another place; at once for 0. `song` is `null` when nothing plays that
has a name. If nothing changed within `secs` (30 at most): `{"type":"song","now":null}`.
`rev` only says whether it is the same; do not compare sizes.

```json
{"type":"song_picture","id":"9f2c51d07a3be846","from":0}
{"type":"song_picture","part":{...}}
```

`part` is `null` when the PC plays something else by now. Ask only for a picture that the
phone does not have.

- Keep asking only while Home is on the screen, on a connection of its own, and close that
  connection when Home is left. Ask for short waits (10 s).
- The PC listens to its players only while a phone asks and for 10 seconds after. Otherwise
  there is no listener, no event and no thread, and the song and its picture are forgotten.
- It is the player that Windows calls the current one, the same that the media keys go to.
  When that ends, there is no song until Windows names another.
- `{"type":"run","command":{"do":"previous_track"}}` presses the key for the one before, as
  `next_track` does for the next.

## Phone to PC, if the person allows it

`media_report` (see `phone-sound.md`) gets one more field, `"song"`, as above. It is there in
every report as long as the phone plays something it may tell; without it the PC forgets the
song. It is sent on change only. An older PC does not look at it.

The picture goes only when the PC wants it, which is while its small window shows the phone
and does not have it. The PC adds an action to the answer of `media_wait`, which an older
phone passes over:

```json
{"type":"media","actions":[{"do":"song_picture"}]}
```

The phone then sends the picture of what it plays now, part by part, over the connection for
its reports. Each is answered with `{"type":"media","actions":[]}`:

```json
{"type":"phone_picture","part":{...}}
```

No PC of before this asks for one, so none is ever sent such a request.

## Rust

`song::{Song, SongNow, Picture, PicturePart, Parts}`, `State::song`,
`Command::PreviousTrack`, `MediaAction::SongPicture`, and on the phone's `Session`:
`song_wait(secs, seen)`, `song_picture(id)`, `report_song(media, battery, song)` and
`phone_picture(&picture)`.
