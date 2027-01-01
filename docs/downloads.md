# The PC's downloads on the phone

The owner's download manager "Gopeed Custom" runs on the PC. Tether on the PC talks to it over a
pipe inside Windows; the phone talks only to Tether, over the normal link (TLS, paired devices
only). Same JSON envelopes as the rest of `tether-link`; the phone asks, the PC answers.

What somebody downloads is private. Links, magnets, torrents, names and passwords are never
written to a log, neither here nor there. Claude never hears of any of this.

## Does the PC support it?

`State` gets `"downloads"`:

| | |
| --- | --- |
| missing or `null` | an older PC, or one that cannot. **Send none of the requests below**: an older PC drops the connection on a request it does not know |
| `false` | the switch "Downloads on your phones" is off on the PC. No card on Home |
| `true` | on. It says nothing about whether Gopeed Custom runs: that comes with the list |

The PC gives this from memory and never asks Gopeed Custom for it.

## The calls in Kotlin

To be added to `Native` (all block, off the main thread):

```kotlin
external fun downloadsWait(handle: Long, secs: Int, seen: Long): String
external fun downloadsCard(handle: Long, secs: Int, seen: Long): String
external fun downloads(handle: Long, ask: String): String
external fun downloadsTorrent(handle: Long, torrent: ByteArray): String
external fun waitAll(handle: Long, secs: Int, seen: Long, paused: Int, downloads: Long, camera: Int, cameraSeen: Long, lenses: String): String
```

Each gives `{"ok": …}` or `{"error": "<code>"}` as every call does. `unavailable`: this PC has no
downloads. `invalid`: the text of `ask` could not be read. A download that was refused is **not**
an error but `{"ok":{"is":"no","why":"…"}}`.

| Call | Connection | Asked when |
| --- | --- | --- |
| `downloadsWait` | one of its own | while the page Downloads is on the screen |
| `downloadsCard` | one of its own | while Home is on the screen, and `state.downloads` is `true` |
| `downloads`, `downloadsTorrent` | another one: `cancel` and `remove_file` can take a minute | when the person does something |
| `waitAll` | the one that waits to be called (`RingLoop`) | instead of `waitRing` and `waitWatching`, when `state.downloads` is not `null` and the person wants to hear of finished downloads |

Leaving the page ends its wait with `cut(handle)`. The PC then stops asking by itself.

## The list: `downloadsWait(handle, secs, seen)`

`seen` is the last `rev`, 0 for the first time. `secs` is 30 at most. The answer comes as soon as
there is something the phone does not have, at most about once a second, or `{"ok":null}` after
`secs`. Then ask again at once.

```json
{"ok":{"rev":1798672000000318,"is":"list","full":true,"finished":250,
 "rows":[{"id":"V1StGXR8_Z5jdHi6B-myT","name":"مسلسل","state":"downloading","size":734003200,
          "done":104857600,"speed":5242880,"files":12,"torrent":true,"added":1798362000000}],
 "after":{"can":true,"action":"nothing","phase":"off","seconds":0,"paused":0,"failed":false},
 "can_keep":true}}

{"ok":{"rev":1798672000000321,"is":"list","gone":["4f90d13a42bKwQ2mXn7Lp"],"finished":249,
 "after":{"can":true,"action":"nothing","phase":"off","seconds":0,"paused":0,"failed":false},
 "can_keep":true}}
{"ok":{"rev":1798672000000322,"is":"not_running","finished":0}}
{"ok":{"rev":1798672000000323,"is":"not_running","starting":true,"finished":0}}
{"ok":null}
```

| Field | |
| --- | --- |
| `rev` | for the next question. A `Long`; do not compare sizes |
| `is` | `list`: here they are. `off`: switched off on the PC, also in the middle of a wait. `not_running`: Gopeed Custom does not run; offer "Start it". `no_gopeed`: it is not on this PC, or another program is in its place; the PC's window says more. `no_answer`: it runs and does not answer. `door_closed`: it runs, but its own switch for Tether is off, or it is a build without one; "Start it" does not help. Anything else: `unknown` |
| `starting` | with `not_running`: it was started just now. Missing means `false` |
| `full` | `true`: forget all rows known so far. Missing means `false` |
| `more` | `true`: ask again at once with the new `rev`, there is more of the same |
| `rows` | new or changed downloads. Each replaces the one with the same `id`. Missing when there are none |
| `gone` | ids that are not in the list any more. One the phone never knew may be among them. Missing when there are none |
| `finished` | how many finished ones there are in all. Without a list it is 0 and means nothing |
| `after` | what happens when all finish. Always all of it, and missing without a list |
| `can_keep` | `true`: an unfinished download can be removed and keep what has arrived, see "Removing an unfinished download". It is in every answer with a list, changed or not, so the last answer counts. Missing means `false`: an older Gopeed Custom, or not known |

- With `full`, `rows` has all that are not finished, and the finished ones that still upload or
  unpack. The other finished ones are on the pages of `finished`. Later, a download that has just
  finished comes once more as a row with the state `finished`.
- A `finished` row can come at any time without `full`, also one that finished long ago: in the parts
  after a `more`, or when something about it has changed. It belongs to the finished ones, whether it
  was known or not, and says nothing about having finished just now: `waitAll` does.
- The order of the rows means nothing: sort by `added`.
- When `finished` changes, the pages have changed: load them again if they are on the screen.
- It may go on being asked with `off`, `not_running` and the others: it costs nothing and tells
  when that is over.

### A row

| Field | Missing means | |
| --- | --- | --- |
| `id` | | text, to be repeated exactly |
| `name` | | can be empty while the PC does not know it |
| `state` | | `downloading`, `waiting` (for its turn), `paused`, `failed`, `finished`, or `unknown` |
| `size` | not known | bytes. Without it: no bar and no time left |
| `done` | | bytes |
| `speed` | not known | bytes a second |
| `files` | not known | how many |
| `torrent` | `false` | |
| `uploading` | `false` | a finished torrent still gives to others; `pause` ends that |
| `up_speed` | not known | bytes a second given to others |
| `can_unpack` | `false` | offer "Unpack" only when `true` |
| `unpack` | never unpacked | `{"state":"running","percent":62}`; `state`: `waiting`, `running`, `done`, `failed`, `unknown`. `why` with `failed`, and with `done` when the archive was kept |
| `why` | | only with `failed`: a code |
| `added`, `finished` | `finished`: not known | milliseconds since 1970 (UTC) |

### Names

**The PC neutralises them, once and for all calls** (and the phone's half of `tether-link` does it
again on what arrives): signs that turn the direction of writing and control characters are taken
out, `/` and `\` become `_`, a very long name loses its middle to `…` and keeps its ending. The
joiners that Persian and Indic words need stay. What is left for the phone: show a name as plain
text in an element of its own, with the direction taken from the text, so that an Arabic name does
not turn what stands beside it.

### `after`

`can` `false`: this PC cannot, offer nothing. `action`: `nothing`, `sleep`, `shut_down`. `phase`:
`off`, `waiting` (for the downloads) or `counting`, then `seconds` are left, from 60. `paused`: so
many paused downloads hold it up. `failed`: the last one did not work.

## The card: `downloadsCard(handle, secs, seen)`

The same way of asking, with a `rev` of its own.

```json
{"ok":{"rev":1798672000000020,"is":"list","downloading":2,"waiting":1,"paused":1,"failed":0,
       "unpacking":0,"percent":43,"speed":22544384,"finished":3}}
```

`percent` is of those that download and have a known size, all together; missing when none has.
`speed` is all together, in bytes a second. `finished` is what it is in the list: how many finished
ones there are in all; missing: not known, as from a PC that does not say it, or without a list.
A change of `finished` alone comes with the next numbers and never sooner. New numbers come every 2 seconds while something
downloads and Home is open, every 5 seconds otherwise.

It is a wait of its own and not a part of `songWait`: that one is answered when the song
changes, belongs to a PC that can tell its song, and would answer every 2 seconds with a song
that has not changed.

## Doing something: `downloads(handle, ask)`

| `ask` | Allowed when | `ok` |
| --- | --- | --- |
| `{"do":"start"}` | not running | `{"is":"ok"}`; the list then says `starting`, and is there after some seconds |
| `{"do":"pause","id":"…"}` | `downloading`, `waiting`, `paused`, or `finished` with `uploading` | `{"is":"row","row":{…}}`, as it is afterwards |
| `{"do":"go_on","id":"…"}` | `paused`, `waiting`, `downloading` | the same. The row can be `waiting`, and another one can have to wait for it |
| `{"do":"try_again","id":"…"}` | `failed`, `downloading` | the same |
| `{"do":"remove","id":"…"}` | `finished`, not while it unpacks | `{"is":"removed","moved":0,"stayed":0,"folder_stays":false}`. The file stays on the PC |
| `{"do":"remove_file","id":"…"}` | the same | `{"is":"removed","moved":1,"stayed":0,"folder_stays":false}`. Ask the person first |
| `{"do":"cancel","id":"…"}` | everything that is not `finished`, also `failed` | the same. What has arrived goes to the Recycle Bin. Ask the person first |
| `{"do":"cancel","id":"…","keep":true}` | the same, and only while the list says `can_keep` | `{"is":"removed","moved":0,"stayed":0,"folder_stays":false}`. What has arrived stays on the PC, untouched |
| `{"do":"finished","page":1}` | | a page, see below |
| `{"do":"look","link":"https://…"}` | `http`, `https`, `magnet`; at most 8 KB | `{"is":"look","look":"a3f5c0d1e2b49786"}` |
| `{"do":"look_result","look":"…","page":1,"secs":20}` | | see below |
| `{"do":"look_stop","look":"…"}` | | `{"is":"ok"}` |
| `{"do":"download","look":"…","folder":0,"files":[0,1,3]}` | after `ready` | `{"is":"added","ids":["…"],"missing":0}` |
| `{"do":"unpack","id":"…","delete":false,"password":"…"}` | `finished` with `can_unpack` | a row. `needs_password` and `wrong_password`: ask the person, send it again |
| `{"do":"after","action":"sleep"}` | | `{"is":"after","after":{…}}`. `nothing` also cancels a countdown |

What is not allowed: `{"is":"no","why":"wrong_state"}`. There is nothing that takes a path or a
file's name, and nothing for all downloads at once.

`removed`: `moved` files are in the Recycle Bin, `stayed` files are still on the disk, `why` says why
for the first of these; `folder_stays`: its own folder is still there. It is off the list in every
case, also when files stayed.

`still_working`: it goes on, and the list shows what comes of it.

```json
{"is":"finished","page":1,"pages":5,"count":249,"rows":[{…}]}
```

50 on a page, the newest first. A page beyond the last has no rows. Rows move to other pages when
something finishes or is removed: drop doubles by `id`.

### Removing an unfinished download

| `can_keep` of the last list | Show |
| --- | --- |
| `true` | two entries: "Remove from the list" (`cancel` with `"keep":true`) and "Delete the file too" (`cancel` without `keep`) |
| missing or `false` | one: "Cancel download" (`cancel` without `keep`). It deletes what has arrived, so say that |

**Never send `keep` unless the last list said `can_keep`.** A PC from before this field does not know
`keep`, reads a plain `cancel` and deletes the file. A PC that knows it refuses with `unsupported` when
Gopeed Custom cannot do it or nobody knows yet, and does nothing at all: it never makes a `cancel`
without `keep` of it. `can_keep` can change while the page is open, when Gopeed Custom is replaced by an
older or a newer one. `keep` left out is `false`, so an older phone cancels as before.

### Adding a download

1. `look`, or `downloadsTorrent(handle, bytes)` with the content of a `.torrent` file (4 MB at most,
   it goes in pieces by itself). Nothing is downloaded yet.
2. `look_result` with `secs` 20 (left out: 0, an answer at once; `page` left out: the first), again and again while the answer is `{"is":"looking"}`. It comes
   back as soon as something is known. A magnet can take 10 minutes, then it is `nobody_found`.
3. `{"is":"look_failed","why":"not_found"}`, or

```json
{"is":"ready","name":"Hiking maps of Europe","size":6601000000,"torrent":true,"count":5,
 "page":1,"pages":1,
 "files":[{"n":0,"name":"maps-north.zip","folder":"Maps","size":1300000000}],
 "folders":[{"n":0,"name":"Downloads"},{"n":1,"name":"Videos"}]}
```

   100 files on a page; ask for the others with `page`. `web_page` `true`: the server sent a web page,
   often to sign in at, and not the file. `folders`: six at most; none: a folder has to be set in
   Gopeed Custom first. `size` is missing when not known, `folder` when there is none; `name` can be empty.

   **The `n` of the files are 0 to `count` - 1, without gaps, in the order of the list**: the page `p`
   begins with `100 * (p - 1)`. The PC promises that, whatever numbers Gopeed Custom has. So files of
   pages that were never loaded can be picked too, as with "all but this one". The `n` of the folders
   promise nothing: send only one that was shown.
4. `download` with the `n` of a folder and the `n` of the files; without `files`: all. After that the
   look is used up. When it is refused, the look stays.
5. `{"is":"added","ids":["…"],"missing":0}`. Nearly always one id. A link can lead to several files that
   each become a download; `missing` is how many of those could not be added, and the others are in the
   list. Above 0, tell the person, with `missing` of `missing` + the number of `ids`: "2 of 5 could not
   be added". If none could be added it is not `added` but `no`, with the reason.

**A look belongs to the connection (`handle`) it was begun on.** All of these calls go over that one,
and when it ends, the PC gives the look up: closing the sheet is `look_stop` or `close(handle)`,
and a phone that vanishes leaves nothing behind. While the person looks at the result, ask
`look_result` with `secs` 0 every minute, or the PC forgets it after two (`no_such_look`: look
again). While a `look_result` is waiting, only `cut(handle)` ends it early.

Up to 8 looks at once for all phones together (`too_many_looks`). One torrent file at a time for
each phone: a second one takes the place of the first.

## All codes of `why`

The phone has its own words for each. A code it does not know reads as `unknown`.

- From Tether: `off`, `not_running`, `no_gopeed`, `no_answer`, `door_closed` (it runs, but its own
  switch for Tether is off or it is an older build), `not_allowed` (only for `start`: Tether itself was
  started as administrator on the PC, and starts no program with such rights).
- Refused: `bad_request`, `unknown_action`, `too_large`, `no_such`, `wrong_state`, `still_working`,
  `busy`, `closing`, `bad_link`, `bad_torrent`, `too_many_looks`, `no_such_look`, `not_ready`,
  `bad_folder`, `bad_files`.
- A download, a look or an unpacking failed: `nobody_found`, `not_found` (the file, on the server),
  `needs_sign_in`, `server_busy`, `server_error`, `refused`, `no_connection`, `timeout`,
  `bad_certificate`, `changed`, `damaged`, `disk_full`, `no_access`, `missing`, `unsafe_name`,
  `bad_name`, `already_there`, `unsupported`, `needs_password`, `wrong_password`, `no_archive`,
  `archive_kept`, `not_finished`.
- Files stayed: `no_bin`, `too_big`, `in_use`, `shared`, `finished`, `wrong_name`, `there_before`,
  `other_file`.
- `unknown`.

## A download has finished: `waitAll(handle, secs, seen, paused, downloads, camera, cameraSeen, lenses)`

The one wait for everything: `camera.md` has the rest of it. `downloads` is the last `mark`, 0 for none,
or -1 when the phone does not want to hear of them.

```json
{"ok":{"ring":null,"paused":true,"downloads":{"mark":1798672000000007,"count":1},"camera":null}}
```

- It is answered at once when `mark` is not the last one: for 0 that is only to get the first
  `mark`, with `count` 0. Keep the `mark` and ask again.
- `count` is how many have finished since: above 0, show one notification. There is no name in it,
  and none is ever sent this way.
- `downloads` is `null` while the switch on the PC is off. The wait is held all the same, for `secs`
  or until the phone rings or the pause changes, and it ends when the switch goes on.
- After a restart of Tether on the PC the old `mark` means nothing: `count` is 0 and a new one comes.

## What this costs on the PC

Tether asks Gopeed Custom only while a phone wants to know, and once for all phones together:

| Situation | Asked | |
| --- | --- | --- |
| no phone waits, or the switch is off | nothing | no thread, no open pipe |
| a page with downloads is open | every second | only what changed |
| only Home is open | every 2 seconds while something downloads, otherwise every 5 | |
| a phone waits for "finished" and something downloads | every 15 seconds | |
| the same, and nothing downloads | nothing | see below |
| the same, and Gopeed Custom does not run | nothing | its pipe is tried every 15 seconds |
| the page has just been closed | as before for 5 seconds more | so that turning the phone does not begin anew |

Something may begin at the PC while nothing downloads. To notice it, Tether reads every 15 seconds
how much the process of Gopeed Custom has written so far, which Windows counts anyway. Gopeed Custom
does nothing for this and is not woken. Only when that has grown by 4 KB is the list asked for, once.

## The pretend PC

`cargo run -p tether-link --example fake-pc -- <address> <folder>` has made-up downloads that move,
finish, fail, unpack and can be steered. What it does for which link, and how to switch it off or
stop it, is written at its top.

## On the wire

`{"type":"downloads_wait","secs":…,"seen":…}` → `{"type":"downloads_now","now":…}`;
`{"type":"downloads_card",…}` → `{"type":"downloads_card","now":…}`;
`{"type":"downloads","ask":{…}}` → `{"type":"downloads","answer":{…}}`;
`wait` has the optional field `downloads` both ways.

- A message holds 64 KiB. The list goes in parts (`more`); on the pages of finished ones and of files
  names get shorter when there are too many long ones, and nothing is left out.
- A torrent goes in pieces of 45,000 bytes:
  `{"do":"look_torrent","size":123456,"from":0,"data":"<base64>"}`, answered with
  `{"is":"more","from":45000}` and at the end with `look`. Out of order, too large, or not beginning
  like a torrent: refused, and nothing is left of it. After a minute of silence it is dropped.
- `files` of `download` travels as one bit for each file in base64, the lowest first, so that also a
  very long choice is one message (200,000 files at most). A list of numbers is understood too.
  A number of 200,000 or more is not `bad_files`: it gives `{"error":"invalid"}`.
- An action that a newer phone knows and this PC does not is `unknown_action`, and the connection
  goes on.
- Everything of Tether's own that held a password is wiped after use, on both sides: the message, the
  text taken out of it, and the question to Gopeed Custom. What cannot be wiped: the phone's `String`
  and what Android copies of it, and, when `"`, `\` or `/` in it had to be escaped, the place where the
  JSON reader puts such a text together.

## What is fixed, and what may still change

Fixed, to build against: the calls and their signatures, all field names and their meaning, the
states, the codes, the limits, and that anything unknown reads as `unknown`. From here on the
messages only get more: a new field, a new code or a new action, never a changed or a missing one.

May still change, without a new message:

- how often the list, the card and the "finished" signal come (now 1, 2 or 5, and 15 seconds);
- which of `not_running`, `no_gopeed`, `no_answer` and `door_closed` is said in rare cases, such as
  another program at the pipe. Have words for all four in every place;
- how soon `starting` ends when the program does not come up (now 30 seconds).
