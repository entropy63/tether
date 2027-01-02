# Match phone and Match tablet: the messages

While a device shows the PC's picture, the PC's monitor can take its shape. Everything here is one more
field in messages there are: an older app or PC does not look at a field it does not know. The rules are in
`tether-control/src/shape`, the types in `tether-link/src/screen.rs`.

## What the PC can do

In `State`:

| Field | `null` or absent | `false` | `true` |
| --- | --- | --- | --- |
| `match_shape` | it cannot: hide the choice | the switch on the PC is off | a phone's shape, and that of a tablet that lies |
| `match_upright` | it cannot, or is older: a tablet that stands has only Fit | the same switch is off | that of a tablet that stands as well |

`match_upright` has the same value as `match_shape`, or none. An older PC has no `match_upright`.

## Asking

The ask of `{"type":"screen","ask":{...}}`:

```json
{"screen":null,"height":1080,"fps":60,"shape":{"width":2800,"height":1752}}
{"screen":null,"height":1080,"fps":60,"shape":{"width":2800,"height":1752,"upright":true}}
{"screen":null,"height":1080,"fps":60,"shape":{"width":2800,"height":1752},"over":false}
```

* `shape`: the whole display in pixels, the **long side always as `width`**, also when it stands.
* `shape.upright`: `true` from a tablet that stands. Leave it out otherwise; a phone never sends it. Only to
  a PC whose `match_upright` is `true`: an older one would give the shape of one that lies, and a newer one
  that does not offer it keeps the monitor as it is and says nothing of a shape.
* `over`: only from the gamepad, and only beside a `shape` (beside a `size` it is not looked at). Leave it out
  in the preview.

| `over` | Nothing in full screen | A program without borders fills the screen | A game owns the screen |
| --- | --- | --- | --- |
| left out (preview, older app) | matched | `busy` | `busy` |
| `false` (gamepad opens) | matched | `busy`: a tap is needed | `owned` |
| `true` (the person tapped "Match now") | matched | matched | `owned` |

`over` being there at all also says how the monitor goes back after the viewing: with it, only a game that owns
the screen is waited for; without it, a program without borders as well. The last viewing counts. If Tether on
the PC dies, both are waited for.

## The answer

`shape` in `ScreenInfo`, in the answer and in every later packet of kind 6 (`Info`):

| `shape` | Meaning |
| --- | --- |
| `matched` | It has the shape, or had it but for less than 1 % of a side: then nothing was changed |
| `trial` | The same, new to this monitor: back after `trial_left` seconds unless `keep_shape` with `keep: true` comes. Each way a tablet is held is asked about once |
| `busy` | See above; nothing was changed |
| `owned` | **New.** A game owns the screen; nothing was changed. Only to an ask that had `over` |
| `borrowed`, `failed` | As before |
| absent | The monitor has its own shape |

After `owned` leave the viewing open and do not ask again by yourself. The PC looks once a second, and when it
found no game three times in a row it sends **one `Info` with no `shape`**, with the size the pictures have at
that time (often the same: the decoder can stay). Then open a new viewing with the same `shape` and with `over`
as the person has left it. It is sent once in a viewing. `owned` can also come later, in an `Info`: a game has
set a size of its own over the shape.

After `busy` to `over: false` ask with `over: true` only after the person's tap. An **older PC** ignores `over`
and answers `busy` both times: `busy` to `over: true` means Fit, and no further try.

Turned, the tablet opens a new viewing with the other shape. The PC puts the old one back and takes the new one.

## The sizes

Lying, the width of the monitor is kept, or its height for a device squarer than it. Standing, its height. On a
monitor of 2560 x 1440 a tablet of 2800 x 1752 gives 2302 x 1440 lying and 902 x 1440 standing. Both sides are
even. Only devices whose long side is 1.2 to 3.0 times the short one are taken.
