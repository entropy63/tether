# App launcher: open the PC's apps from the phone

Approved by the owner on 26 December 2026 from the drawing `design/ideas/board-launcher.png` (outside the repo). For PC 0.12.0 and phone 0.9.0.

## What it is
Home on the phone gets **one row, "Open an app", at the bottom under the timer**. No apps on Home; the timer keeps its full width. The row opens a page with a search field, the pinned apps (if any) and all apps of the PC's Start menu, with their real icons. A tap opens the app on the PC. Holding an app offers "Open on <PC>" and "Pin to the top" / "Unpin". Launch only: closing apps, arguments, files and folders are not part of it.

## Messages
Over the normal link, JSON envelopes as in `tether-link`.

`State` gets `"apps": true` when this phone may open apps: the PC can list them, and the phone has the right to use mouse and keyboard (the same right, no new switch). An older PC does not send it, which reads as `false`. **The phone shows the row, and sends the messages below, only when it is true.** The PC checks the right again on each message.

```json
{"type":"apps","seen":0}
{"type":"apps","list":{"rev":8123,"apps":[{"id":"9f2c51d07a3be846","name":"Calculator","stamp":514229}]}}
{"type":"apps","list":null}
```
- `seen` is the `rev` the phone has, 0 for none; `null` means nothing changed. `rev` only says whether it is the same list. The PC reads Windows' list again when asked and the last reading is older than 5 s: a newly installed app shows the next time the page opens. Nothing watches or polls.
- `id`: 16 hex digits made from what Windows calls the app, the same after a restart of the PC, so pins and stored icons stay good. Opaque to the phone.
- `stamp` (0 to 2^32-1): another number when the icon may be another one.
- In order of name as a person reads it (no regard to capitals). At most 400 apps, names at most 64 characters, and the whole message under the 64 KB limit of a frame, whatever the names are.

```json
{"type":"app_icons","ids":["9f2c51d07a3be846"]}
{"type":"app_icons","icons":[{"id":"9f2c51d07a3be846","png":"<base64>"}]}
```
- At most 12 ids in one request. PNG, 96 x 96, see-through where the icon is. An app without a picture has `"png":null`. The PC answers with as many, in the order asked, as fit in one message, and always at least one; the phone asks again for the rest. An unknown id is `null`. A PNG over 40 KB is made smaller.

```json
{"type":"run","command":{"do":"open_app","id":"9f2c51d07a3be846"}}
```
- Answered with the state, as every command. `invalid`: not in the list (removed). `unavailable`: the PC is locked. `failed`: Windows said no.
- It goes over the apps page's own connection, never Home's, so that volume and sleep do not wait for an app that is slow to open; the PC has 6 s for the whole of it. The phone sends it once or not at all: without a connection it tries once to make one, and an open that was lost with its connection is never sent again.

## What the PC lists
Windows' own list, the same as the Start menu's (`shell:AppsFolder`): desktop programs and Store apps. Left out: entries that open a website; documents (`.txt .chm .htm .html .pdf .rtf .url .md` and the like); uninstallers; help, readme, licence, manual, release notes and "website" entries. Judge by what the entry opens first and by its name second, and the name only by whole words, so that "Help Desk" by a real program is not lost without need. Two entries of the same name that open the same thing are one row.

The app is started as the owner would from the Start menu, by its shell item, never through a command line, and never with more rights than Tether has. If Windows asks a question for it (administrator rights), that shows on the PC. The new window should come to the front.

## Phone
- Row: dimmed and not pressable while the PC is not reached, as the other rows; missing when `apps` is false.
- Page "Open an app" with the PC's pill. Stored list first (at once), then the fresh one, without jumps. Icons are asked for only for apps that are on the screen or soon will be, kept on the phone by `id` and `stamp` (at most 8 MB, oldest out), and a quiet letter tile stands in until they come.
- Search: a word anywhere in the name, no regard to capitals or accents; "3 apps", "No app with that name". The clear cross and Back empty the search first.
- Tap: "Opening Calculator on <PC>" for a moment; the page stays. A second tap within a second does nothing. Locked: "<PC> is locked. Unlock it first." Removed: "Calculator is no longer on <PC>", and the list is read again. No answer: "<PC> did not answer".
- Hold: the sheet of the drawing. Pins are kept per PC, in the order they were pinned; a pin whose app is gone is not shown and comes back with the app. No pins: no "Pinned" heading.
- States: first load, PC not reached (the stored list is shown, dimmed, with one line that says so), nothing to show.
- Large text up to 2x, 360 dp, lying down, light, dark and black, screen reader names ("Calculator, opens on <PC>"), targets of 48 dp.

## Cost
Nothing runs, waits or is asked while the page is closed. On the PC the list and icons live only in memory, and go 5 minutes after the last ask without a thread that wakes for nothing in between.

## Security
The phone can only name apps from the PC's list, never a path, file, address or argument. The id is looked up in the list the PC made itself. Names of apps are not logged on either side.
