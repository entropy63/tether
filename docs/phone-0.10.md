# PC 0.10.0: what the phone app needs

All of it is optional on both sides: an older app or PC ignores what it does not know.
No real addresses or device names belong in this file or in tests.

## Away from home (Tailscale)

`PcInfo.away` (answer to `hello` and `pair`): the PC's Tailscale IPv4, same port as at
home. Empty when the PC has no Tailscale; keep the last list then. The PC lets a
Tailscale caller in only on that address, and pairs new phones at home only
(`Refused: code_expired` otherwise). Keep the wake list learned at home: away from
home it cannot wake anything.

## Battery

`media_report` may carry `"battery":{"percent":0..100,"charging":bool}`
(`Session::report(media, Some(battery))`). Send it with every report, and report on
connect and when percent or charging changes. No timer. The PC shows it in the tray
popup, and hides it for an app that sends none.

## Sending a file from the PC

Inside clipboard sync (`docs/sync-protocol.md`). The person picks a file on the PC; it
becomes a history item like a copied file, and the phone is asked to fetch it at once.

* The phone's `wait` carries `"takes_files":true` (`waiter().taking_files()`). Without
  it the PC only says "tap Transfer on the phone".
* `news` then has `"offered":["id"]` (`News::offered`). Run `sync`, then call
  `download_again_step(store, session, id, folder, now)` until `Done`: a file the phone
  already has is fetched again, because the person asked again. Show progress and a
  Cancel. No tap is needed to start; on mobile data too (Send is the person's action).
* Cancel on the phone, or giving up (no space, no permission):
  `refuse_offer(session, id, folder, now)`.
* Cancel on the PC: the next piece is answered `cancelled` (`Progress::Cancelled`).
* The connection dropping is not a failure: go on from where it stopped. An offer the
  phone has not asked about for 30 s is listed again in the next `news`, so ignore ids
  already being fetched.
* The PC counts progress from the pieces it serves. One file per send, up to the usual
  8 GB.
