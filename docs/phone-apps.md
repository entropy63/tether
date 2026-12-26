# Opening the PC's apps from the phone

For PC 0.12.0 and phone 0.9.0. The apps are those of the PC's Start menu. The phone can
only name one of them by its id: never a path, a file, an address or an argument.

`State` gets `"apps": true` when the PC can list its apps and phones may use its mouse
and keyboard: opening apps goes with that right, which the PC checks again on every
message. An older PC does not send it, which reads as `false`. **The phone shows the row,
and sends the messages below, only when it is true**: an older PC drops the connection on
a request it does not know.

## The list

```json
{"type":"apps","seen":0}
{"type":"apps","list":{"rev":8123,"apps":[{"id":"9f2c51d07a3be846","name":"Calculator","stamp":514229}]}}
{"type":"apps","list":null}
```

- `seen` is the `rev` the phone has, 0 for none. `null`: still that list. `rev` only says
  whether it is the same one.
- Answered at once, not held. The PC reads Windows' list when it is asked and the last
  reading is older than 5 seconds. Nothing watches or polls; ask when the page opens.
- When Windows is too slow for the whole list, as the first time after a start of the PC,
  the last whole one is answered. Without one it is the part that was read, and the next
  request has the PC read it again. Nothing marks a part, but its `rev` is another one,
  so ask each time the page opens.
- A part is only for a phone that has no list: when `seen` is not 0 the answer is `null`.
- `id`: 16 small hex digits, the same after a restart of the PC, so it can be stored.
- `stamp`: another number when the icon may be another one. Keep icons by `id` and `stamp`.
- In order of name, without regard to capitals. At most 400 apps and 64 characters a
  name. If all of it is still more than one message takes, the longest names are cut to
  the length that fits; no app is left out for that.

## The icons

```json
{"type":"app_icons","ids":["9f2c51d07a3be846"]}
{"type":"app_icons","icons":[{"id":"9f2c51d07a3be846","png":"<base64>"}]}
```

- At most 12 ids, or the request is refused as `invalid`, as is an id that is not 16 small
  hex digits.
- PNG, 96 x 96, see-through where the icon is, 40 KB at most. `null`: no picture, or no
  such app.
- In the order asked, as many as fit in one message and as the PC had ready, and always at
  least one. Ask again for the rest.
- While the PC has read only part of its list, the answer ends before the first app that is
  not in it. When that is the first one asked for, the list is read again, and if it still
  is not there the answer is `unavailable`.

## Opening one

```json
{"type":"run","command":{"do":"open_app","id":"9f2c51d07a3be846"}}
```

Answered with the state, after 6 seconds at most. Send it over the connection of the page
with the apps, not over Home's: nothing else is answered there meanwhile.

`invalid`: not in the list (removed): ask for the list again. `unavailable`: the PC is
locked, or phones may not use its mouse and keyboard. While Windows shows a question about
administrator rights, the PC counts as locked. `failed`: Windows said no, or the PC could
not try it in time (then it is not started later either), or it could not read enough of
its list to know whether the app is still there.

An app that needs administrator rights has Windows ask the person at the PC. The answer to
the phone waits 3 seconds for the start and then says that it went well, so the phone is
not told of an app that fails later, or of a "no" to that question.

## Rust

`types::{AppEntry, AppList, AppIcon}`, `Request::{Apps, AppIcons}`,
`Response::{Apps, AppIcons}`, `Command::OpenApp`, `State::apps`, and on the phone's
`Session`: `apps(seen) -> Option<AppList>` and `app_icons(ids) -> Vec<AppIcon>`. For
Android: `Native.apps(handle, seen)`, whose `ok` is the list or `null`, and
`Native.appIcons(handle, ids)` with `ids` a JSON array, whose `ok` is the array of icons.
Neither side prints the names of apps.
