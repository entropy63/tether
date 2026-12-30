# Phone sound: controlling the phone's media from the PC

For PC 0.7.0 and phone 0.3.3. It goes over the normal Tether link (TLS, paired
phone only), not Bluetooth. Messages are the same JSON envelopes as the rest of
`tether-link` (`{"seq":n,"body":{"type":...}}`). The phone always asks; the PC
answers.

## Does the PC support it?

`State` gets one field, `"phone_sound": true`. An older PC does not send it, which
reads as `false`. **The phone sends the two requests below only when it is true**
(an older PC drops the connection on a request it does not know). After opening its
connection, the phone reads the state once (`get_state`) to learn this.

## Phone to PC: what is playing

```json
{"type":"media_report","media":{"volume":40,"muted":false,"playing":true}}
```

- `volume`: 0 to 100, the phone's media stream (map to and from its own steps).
- `muted`, `playing`: media stream muted; something is playing.
- Answer: `{"type":"media","actions":[]}`.
- Sent **on change only**, never on a timer, plus once before the first
  `media_wait` of each new connection. Join quick changes: at most about five a
  second.

## PC to phone: what to do

```json
{"type":"media_wait","secs":120}
```

The PC holds the answer until there is something to do, or for `secs` (120 at most):

```json
{"type":"media","actions":[{"do":"play_pause"},{"do":"set_volume","percent":35}]}
```

Actions, done in order: `play_pause`, `next`, `previous`,
`set_volume` (`percent` 0 to 100), `set_muted` (`muted` true or false).
`actions` is empty when the time ran out. Ignore an action you do not know.
Then ask again.

- Hold `media_wait` on its own connection, as "Find my phone" does, while the
  background service runs and the phone is on the home Wi-Fi. Same back-off.
- The PC treats the phone as reachable while a `media_wait` is being held (or one
  was answered in the last few seconds). It only queues actions then, and drops
  any not collected within 5 seconds, so nothing happens late.
- After an action changes something, the usual `media_report` follows.
- The song and its picture may go along, if the person allows it: see `song.md`.
- To stop (sync or the switch turned off), **close the connection that holds the
  wait** (`Session::closer`). The PC notices within a second and shows the phone
  as not connected.

## Old and new together

- Old phone, new PC: the phone never reports, so the PC never shows the controls
  for it.
- New phone, old PC: no `phone_sound` in the state, so the phone sends nothing new.
- A paired phone that has reported once is remembered as able, so the PC can say
  "Phone not connected" instead of hiding the row.

## Notes for the phone side (your choice)

Play/pause, next and previous can be sent with
`AudioManager.dispatchMediaKeyEvent`, "playing" read from `isMusicActive` or an
`AudioPlaybackCallback`, and volume changes seen without polling. None of these
needs notification access; only the song itself does (`song.md`). Nothing here has been tried
on a phone.

## Rust (in `tether-link`)

`types::{PhoneMedia, MediaAction}`, `Request::{MediaReport, MediaWait}`,
`Response::Media`, `State::phone_sound`, and on the phone's `Session`:
`media_report(PhoneMedia)` and `media_wait(secs) -> Vec<MediaAction>`. Unknown
actions and volumes over 100 are already dropped there.

# Volume mixer: each PC app's volume on the phone

For PC 0.8.0 and the phone version that goes with it. Like the Windows volume
mixer: one row for each app with a sound session on the output in use. The PC's
own volume and music controls stay as they are.

`State` gets `"mixer": true`. An older PC does not send it, which reads as
`false`. **The phone shows the menu, and sends the messages below, only when it
is true.**

## The list, while the menu is open

```json
{"type":"mixer_wait","secs":10,"seen":0}
```

`seen` is the `rev` of the list the phone already shows, 0 for none. The PC
answers as soon as its list differs from that, at once for 0:

```json
{"type":"mixer","mixer":{"rev":8123,"apps":[
  {"id":"a1","name":"Spotify","volume":80,"muted":false,"playing":true,"system":false},
  {"id":"s","name":"System sounds","volume":100,"muted":false,"playing":false,"system":true}]}}
```

If nothing changed within `secs` (30 at most): `{"type":"mixer","mixer":null}`.

- Keep asking only while the menu is open, on a connection of its own, and close
  that connection when the menu closes. The PC reads the sessions only while a
  `mixer_wait` is being held, so ask for short waits (10 s).
- Several sessions of one app are one row. Ended sessions are left out. Rows are in
  order of name, and do not move when an app starts or stops playing.
  `playing`: it is making sound now. `system`: Windows' system sounds, listed last.
- `id` is opaque and only good for the output in use. `rev` only says whether
  the list is the same; do not compare sizes.
- At most 32 rows; names are at most 64 characters.

## Changing one app

Two new commands, sent with the ordinary `run` request, answered with the state:

```json
{"type":"run","command":{"do":"set_app_volume","id":"a1","percent":40}}
{"type":"run","command":{"do":"set_app_muted","id":"a1","muted":true}}
```

An `id` that is no longer in the list is refused as `invalid` (the app closed):
keep the menu open and take the next list. While a slider is dragged, send at
most about ten a second.

## Rust

`types::{Mixer, MixerApp}`, `Request::MixerWait`, `Response::Mixer`,
`Command::{SetAppVolume, SetAppMuted}`, `State::mixer`, and on the phone's
`Session`: `mixer_wait(secs, seen) -> Option<Mixer>`.

# The PC's microphone: mute and level

For PC 0.11.0 and phone 0.8.0.

`State` gets `"mic":{"volume":70,"muted":false}`, or `null` on a PC without a
microphone. An older PC does not send it. **The phone shows the microphone, and
sends the two commands below, only when it is there.**

```json
{"type":"run","command":{"do":"set_mic_volume","percent":40}}
{"type":"run","command":{"do":"set_mic_muted","muted":true}}
```

- It is Windows' default microphone, and the default one for calls when that is
  another. Both are muted and set together. `muted` is true only when all of them
  are; `volume` is the default one's.
- Answered with the state. `percent` over 100 is refused as `invalid`, without a
  microphone both are `unavailable`, and `failed` means that at least one microphone
  refused: the others were changed. Ask for the state again after `failed`.
- Tether never listens and never logs the microphone's name.

In Rust: `types::Mic`, `State::mic`, `Command::{SetMicVolume, SetMicMuted}`.
