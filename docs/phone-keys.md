# Held keys: Ctrl, Alt, Shift and Win from the phone

For PC 0.8.0 and the phone version that goes with it. `State` gets
`"modifiers": true`. An older PC does not send it, which reads as `false`.
**The phone shows the toggles, and sends anything below, only when it is true**: an
older PC refuses a message with a word it does not know.

Both travel in the ordinary input message, in order with everything else.

## Holding

```json
{"do":"hold","modifier":"ctrl","down":true}
{"do":"hold","modifier":"ctrl","down":false}
```

`modifier`: `ctrl`, `alt`, `shift`, `win`.

- Held like a mouse button: the PC lets go after 3 seconds of silence, when the
  connection ends or a newer one speaks, when the phone is removed and when Tether
  closes. While holding, send an input message at least every second (empty is fine).
- `win` or `alt` pressed and let go **in one message** is a tap: the Start menu, a
  window's menu bar.
- `win` or `alt` let go **in a later message** with no key or click in between does
  nothing, so switching a toggle off again opens nothing. The same goes for a
  release the PC makes by itself.
- While `win` is held, the key `l` locks the PC (and lets everything go): Windows
  does not let a program type Win+L.
- Windows takes Ctrl+Alt+Del from no program.

## Keys for shortcuts

`{"do":"key","key":"c"}`. New names beside `escape`, `tab`, `enter`, `delete` and
`backspace`: `a` to `z`, `0` to `9`, `space`, `minus`, `equals`, `left_bracket`,
`right_bracket`, `backslash`, `semicolon`, `quote`, `comma`, `period`, `slash`,
`backtick`.

They are keys in their US places, sent as keys and not as characters, so Ctrl+C is
Ctrl+C whatever language the PC's keyboard is set to. While a modifier is held,
send letters and digits this way and not as `text`: typed characters do not make
shortcuts.
