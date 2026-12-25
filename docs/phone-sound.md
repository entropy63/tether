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
needs notification access. Nothing here has been tried on a phone.

## Rust (being added to `tether-link`)

`types::{PhoneMedia, MediaAction}`, `Request::{MediaReport, MediaWait}`,
`Response::Media`, `State::phone_sound`, and on the phone's `Session`:
`media_report(PhoneMedia)` and `media_wait(secs) -> Vec<MediaAction>`.
