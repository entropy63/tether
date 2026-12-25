# New messages in PC 0.9.0

The types are in `crates/tether-link/src/types.rs`. A newer phone tells an older PC
by what its `state` leaves out; an older phone ignores what it does not know.

## Phone audio on and off

Nothing new: `{"do":"set_phone_audio_paused","paused":true}` and
`state.phone_audio_paused` (`null`: no phone chosen on the PC). The pause is saved on
the PC, is the same one as in the PC's window and tray, and only a person lifts it.

To hear of a change made on the PC without asking: when `state.audio_watch` is true,
`{"type":"wait","secs":..,"seen":..,"paused":false}` is also answered when the pause
is no longer `paused`. The answer is `{"type":"wait","ring":..,"paused":true}`
(`paused` may be `null`). `Session::wait_watching`. Do not send `paused` while you
have only `null`.

## TV mode settings

`state.tv_settings` is missing or `null` from an older PC: hide the settings.

```json
"tv_settings": {"screen": "second_only", "lights": "off", "sound": null},
"tv_note": null
```

- `screen`: `second_only` (default), `duplicate`, `extend`, `keep` (do not change).
- `lights`: `off` (default), `color` (the effect and color chosen for TV mode on the
  PC; the phone cannot set them), `keep`.
- `sound`: `null` (default: Windows decides) or `{"id":..,"name":..}`. The output may
  be away while the TV is off; show the name.
- `tv_note`: `"sound_missing"` while TV mode is on and the chosen output did not
  appear. It can arrive some seconds after TV mode is switched on.

To change them, send all three:
`{"do":"set_tv_settings","screen":"second_only","lights":"off","sound":null}`, where
`sound` is `null` or an id from `state.outputs` or the one already in `tv_settings`.
They take effect the next time TV mode is switched on.

## Live stats

No new request: ask `{"type":"stats"}` about once a second while the Stats tab is
shown, and not otherwise. An answer takes about half a second; wait for it before
asking again. Two lists are new, both empty from an older PC (then use the old
`gpu_*` and `disk` fields, which are still filled):

```json
"gpus": [{"name": "..", "percent": 41, "celsius": 58, "memory": {"used": 1, "total": 2}}],
"disks": [{"name": "C:", "space": {"used": 1, "total": 2}, "active_percent": 7,
           "read": 1000, "write": 0}]
```

`memory` and `space` are in bytes, `read` and `write` in bytes a second. Every value
but `name` can be `null`: show it as not available, never as zero. `cpu_celsius`
stays `null` for now.
