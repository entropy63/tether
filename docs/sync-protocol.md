# Clipboard sync: protocol and phone guide

Protocol version 1. Code: `crates/tether-sync` (rules of both sides), `crates/tether-clip`
(history store). The phone needs no merge logic of its own: it opens a `Store`, runs a
`Replica` on it, and calls the methods below.

## Building the Android half

```rust
// Once. `key` is 32 random bytes that the Android Keystore wraps; never on disk in the clear.
let (mut store, report) = Store::open(history_dir, &KeyProtector::new(&key))?;
store.set_device(Device::Phone);
store.set_here("", PlaceKind::Phone);          // or Tablet; the PC adds the name it gave the device
store.set_sharing(sync_switch_is_on);          // and again when the switch changes
let mut replica = Replica::open(&state_file);  // replica.forget() after pairing anew
let limits = Limits { text_days: 30, photo_days: 7, video_days: 7, file_days: 7, max_bytes };

// A copy seen on the phone:
store.add(Capture { content, private }, now_ms)?;  // then call sync

// One round (send, then receive). Safe to repeat; an error means "connect again".
let outcome = replica.sync(&mut store, &mut session, &limits, &clock)?;
```

`session` is a `tether_link::Session` (it implements `Channel`). `clock` returns the
phone's time in milliseconds since 1970. Every call blocks on the network.

**Connections.** Hold one `Session` for `wait` and another for `sync` and transfers, so a
new copy is never stuck behind a waiting call. Open them one after another, each proving
itself with a request (`info()`) before the next. Only on the home Wi-Fi.

**Loop.** `replica.waiter()` gives a `Waiter`; `waiter.wait(&mut s1, 55, &clock)` on its own
thread returns `News { changes, wanted }` as soon as the PC has something, or empty after
55 s. Then, on the thread that owns `replica` and `store`: on `changes` call `sync`; for
each one in `wanted` (an id here, or the name between devices: `store.by_name`) call `replica.upload_step(&store, &mut s2, id, &clock)` until it
returns `Done`, `Cancelled` or `Gone` (syncing between pieces when something new comes, so
text is not held up). Take a fresh `waiter()` after each `sync`. Also call `sync` right
after a local copy, pin or delete.

**Clipboard.** `outcome.newest` is an item that was just copied on the PC and is now the
newest: put it on the phone's clipboard (plan: "the newest is the current one"; offer a
switch). `store.content(id)` gives the text or PNG. **No echo:** mark what you set
(`ClipDescription` extras) and ignore it in your capture, otherwise it comes back as a
copy made on the phone. Set `ClipDescription.EXTRA_IS_SENSITIVE` when `item.private`.

**Private copies** (password managers: `EXTRA_IS_SENSITIVE`): capture them with
`private: true`. Never log item text, titles or file names on either side.

**Copied files.** `Content::Files { paths, bytes }` holds real paths. Copy a shared
`content://` file into app storage first and record that path.

**List.** `store.list(Tab::History | Tab::Saved, query, offset, limit)` gives `Item`s:
`from` is the name of another device it was copied on, else `from_phone` says "Phone" or
"PC"; `away` means the content is still on the PC and has a
Transfer button: call `replica.download_step(&mut store, &mut session, id, folder, &clock)`
until `Done`, one call per piece, so the screen can show `Going { done, total }` and a
Cancel (`replica.cancel_download(id, folder)`). Then move the files where the user wants
them (MediaStore).

**User actions.** `store.pin(id, now)`, `store.add_saved(title, text, now)`,
`store.remove(id, tab, now)`, then `sync`.

**Errors.** `SyncError::Refused(Why::Off)`: "Sync is off on the PC"; keep waiting.
`SyncError::Link(_)`: reconnect later. A PC older than 0.3.0 closes the connection on the
first sync message.

## Rules

There are two sets, and each side says which it knows: `rules` in the request and in
`hello`, absent for 1. The smaller number counts. **1, by time**, is for older
partners. **2, by stamps**, is for all others.

### Both

* Clocks: every message carries the sender's `now`; the receiver shifts all times by
  `own now − sender's now`, and nothing may be later than the receiver's now.
* Cleaning by age or size is each device's own and never deletes on the other. Nothing is
  removed for its age while the clock says 2040 or later.
* Copies made while the sync switch is off never leave their device. Copying something
  already shared again while off moves it up on that device only, and what is still to be
  told of it keeps its time. Changing such a copy (pin, title) does not share it; copying it
  again with sync on does.
* Text up to 4 MB and pictures up to 10 MB cross by themselves. Pictures up to 64 MB and
  files (up to 8 GB each, 100 per copy) show name and size and wait for Transfer. Only
  plain text crosses, not formatting. Folders cannot be transferred.
* A file may arrive at most 16 MiB bigger than the size announced for it; more is refused
  (`gone` from the PC, `Progress::Gone` on the phone).
* A file arrives under a `.tether-….part` name and gets its own name only when complete,
  never over another file.

### 1, by time

* Every item has two marks, **history** and **saved**, each `{on, at}`: whether it is in
  that tab and when that last changed. The title goes with `saved`. The later `at` wins.
  Both off = deleted; the times are remembered for a year, so a late copy of something
  deleted afterwards does not return.
* The PC decides every merge (its own wins a tie). The phone sends only what it changed
  and takes the PC's state for everything else.
* The same text or picture copied on both sides becomes one item under the PC's id; the
  phone is told to rename (`renamed`).

### 2, by stamps

* Each of the two marks has a **stamp** `{c, d}`: a count and the device that made it. It
  is made when a person changes the mark and is never changed on its way. The larger stamp
  wins, on every device alike; nobody decides. The same stamp is the same act.
* `c` is the time in milliseconds on the PC's clock, at least one more than the count of
  the stamp it replaces. The PC makes it at once, a phone at the start of the next round,
  written down before anything is sent. Above 2^53 it is refused.
* `d` is the first 8 bytes of the history's epoch, and 0 for what is from before stamps.
* Between devices an item goes by its **name**: the hash of a text or picture, the id of
  anything else. Each device keeps its own id for it. A name must never be in a log, a file
  name or a folder name, as a short text can be guessed from it.
* Files go by their id alone. The same file copied again after a deletion is another item, so
  nothing is concluded from its path: not the deletion of another one, and both are told.
* A deletion is left out of what is told only while the same text or picture is here again and
  is told itself. A copy made with sync off is not told, so it does not stand for the deletion.
* A deletion of something unknown is kept and passed on. It does not touch a copy made
  here while sync was off, but it is kept beside that copy and passed on as well.
* What was cleaned here, or copied here with sync off, stands differently than its stamp
  says; that is never told, and the same act does not undo it. What stood there before such a
  copy is told: that it was taken out of History goes on to the others, by the old rules too.
* Private on one device is private on all, for good. What comes in the clear and is private
  here is told back: by the PC with its new revision, by a phone at the end of the same round.
  That something is private is told even if it was copied here with sync off; nothing else of
  such a copy is, nor the title of what was saved that way.
* `from` is where it was last copied. A deletion remembers it.
* A history that was put back from a copy has another epoch, so everything is compared. The
  phone writes down which one it had, and does so beside an older PC as well.
* Content that a push has sent is held by the PC in memory until the change comes again. If it
  got lost there (sync switched off and on), the phone keeps the item in `held` and sends it in
  the next round, although its cursor has passed it.
* Before the first change by these rules the history is copied to `<folder>.before-stamps`,
  as encrypted as it is, for 14 days. Without that copy (a full disk) the old rules stay.
  `store.copied()` says when it was made, `Store::go_back` puts it back at the next start,
  `store.delete_copy()` deletes it earlier: it still holds what was deleted since.
* Where a file cannot have two names (Android) the copy may lack big pictures (`part` in its
  note). When it is put back they are moved from what was set aside; until all are there the
  note keeps its name, every start tries again, and the old rules stay. As long as that is so,
  what was set aside is not deleted, neither for its age nor by `store.delete_after()`.
* The history that the copy took the place of is moved to `<folder>.after-stamps-<ms>`. It can
  hold passwords too, so it goes 14 days after `<ms>`, or earlier by `store.delete_after()`.
  Only folders with exactly such a name are deleted: one that a person renamed stays, and so
  does a locked history that was set aside (`<folder>.aside-<ms>`).
* The 14 days start again when the clock is or was wrong: made before December 2026 or later
  than now, or seen for the first time after more than 28 days. The last at most twice, as a
  device that is seldom used looks the same. Written into the folder as `kept`.
* The log of the history stays open for a whole round and a whole page (`Store::with_log`).
* A round in which nothing is new is two messages, `hello` and `pull`.

## Wire

Each message is JSON inside `Request::Sync { body }` / `Response::Sync { body }` of the
link (TLS 1.3, pinned certificates, paired phones only, home network only). A frame is at
most 64 KiB, so content goes in pieces of at most 45,000 bytes (base64).

Request: `{"v":1,"rules":2,"now":ms,"op":…}`. Answer: `{"now":ms,"re":…}`.

| op | fields | answer (`re`) |
|---|---|---|
| `hello` | | `hello {epoch, rules?}`; a new epoch means: send everything again. By stamps it begins with `2-` |
| `push` | `changes[≤100]` | `pushed {done[], need[{id,parts}], renamed[[phone,pc]]}` |
| `pull` | `epoch, cursor` | `page {epoch, changes[], cursor, more}` |
| `get` | `id, part, offset` | `data {total, tag, data}` |
| `put` | `id, part, offset, total, tag, data` | `have {offset}`: send from there |
| `wait` | `epoch, cursor, secs≤55, takes_files?` | `news {changes, wanted[], offered?[]}` (`offered`: see `phone-0.10.md`) |
| `cancel` | `id` | `pushed` (the phone will not send what was asked) |

Any answer may instead be `no {why}`: `off`, `gone`, `bad`, `full`, `cancelled`,
`version`. `part` is `"text"`, `"image"`, `"thumb"` or `{"file":n}`.

A change:

```json
{"id":"32 hex","kind":"text|photo|video|file","private":false,"created":0,
 "history":{"on":true,"at":0},"saved":{"on":false,"at":0},"title":null,"from_phone":true,
 "body":{"type":"text","hash":"64 hex","len":5,"text":"hello"}}
```

`body` is absent for a deletion. Other bodies: `{"type":"image","hash","len","width",
"height","thumb":bytes}` and `{"type":"files","files":[{"name","size"}]}`. `hash` is
SHA-256 of `"t"` + text or `"i"` + PNG. By stamps `id` is the name, each mark has
`"stamp":{"c":0,"d":0}`, a deletion has `hash`, and there may be `from` and `home`, each
`{"id":0,"name":"","kind":"pc|phone|tablet"}`: where it was copied, and who has the content.
Text over 8 KB is not inline: it is a `text` part.

## Files on a connection of their own

Since the PC after 0.19.0 and the phone after 0.16.0. Before, each piece of a file was a question and an
answer with 45,000 bytes as base64 in JSON, so a file went no faster than one piece for each way there and back,
however fast the network was.

**How.** `State.files` says that the PC can do it. The phone then opens another connection to the PC (the same
pairing, certificates and check of the list of devices as every other) and sends `Request::Files { up }`. After
`Response::Files` that connection carries only frames: 1 byte of kind, 4 bytes of number, 4 bytes of length, then
the bytes. Kind 0 is a word (JSON, at most 4 KB), kind 1 is a part of a file as it is, at most 256 KB. TLS 1.3
encrypts them; nothing is base64, nothing is packed. One connection carries files one way only, so that the two
sides can never both wait for the other to read. Code: `tether-link/src/files.rs` (frames and how much may be on
its way), `tether-sync/src/lane.rs` (words), `lane/fetch.rs` and `lane/give.rs` (phone), `hub/lane.rs` (PC).

| word | from | means |
|---|---|---|
| `get {n, id, part, offset, tag}` | phone | send this; it has `offset` bytes of the version `tag` |
| `head {n, total, tag, from}` | PC | here it comes, from `from` on (0 when the file is another by now) |
| `put {n, id, part, total, tag}` | phone | this is to come |
| `have {n, from}` | PC | send it from here on |
| `end {n, same, storage}` | sender | that was all; not `same`: the file changed meanwhile, throw it away |
| `kept {n, storage}` | receiver | all of it is here |
| `told {bytes}` | receiver | so many bytes of data since the connection began: every 256 KB, or from 64 KB on when nothing more is there to read |
| `no {n, why}` | either | this one is over: cancelled, gone, sync off, full |
| `arrived {id, storage}` | phone | all files of the item have their names |
| `cannot {id}` | phone | it cannot send this item (any more) |

By stamps `id` is the name here too; a phone asks `Library::called` for it. The PC takes its own ids as well, which
older phones say. `n` stands for one file going once; `storage` is milliseconds, for the log. Unknown words are passed over.

**No waiting.** The sender never waits for an answer to a piece. Up to 32 files are asked for or announced before
the first is through, so small ones follow each other without a pause. A file is opened once. Giving a whole item
its names, with the wait until the disk really has it, goes on beside the connection.

**The same rules.** Only what the history holds and shares is opened, only what someone at the PC asked for is
taken; names, the 16 MiB a file may have grown, the largest size, room on the phone, and the sync switch are as
above. The version (`tag`: size and time of change) is looked at when a file is opened and again at its end.

**Broken off.** What has arrived stays under its `.part` name. The next connection says how much of which version
is there and goes on from that byte. A new connection for the same device and way ends the one before it first, so
two never write to one file. When the phone's network changes it closes the connection and makes a new one. Nothing
comes for 20 s while something should: the connection is given up.

**Stopped.** Either side says `no`; the sender hears it between two pieces and at most 8 MB more arrive, which the
receiver throws away. The connection stays for the other files, and ends 10 s after the last.

**Memory.** Each side holds one piece (256 KB), one buffer for the socket (256 KB), and what is encrypted and not
yet sent (at most one piece twice). The sender stops when 8 MB are on their way that the receiver has not told of:
that is the most a slow disk or phone can make the systems hold. 8 MB fill 1 Gbit/s up to 64 ms there and back.

**Giving way.** Each connection has its own thread and its own socket; the clipboard, the touchpad and the streams
never wait behind a file in Tether. In the network they would: TCP fills every queue on the way. So while a
preview, a gamepad or the camera runs, or a finger has moved in the last two seconds, the sender keeps less on its
way: as much as makes the answers come about 8 ms later than the quickest one so far, never under 256 KB, and in
pieces of 64 KB. That costs little speed on a line that does nothing else (table below).

**Progress** is said at most four times a second. **The log** of both sides gets one line for each finished
transfer: how many files, MB, seconds, MB/s, which way was used, and the seconds spent waiting for the network,
for the own storage and for the other side's. No names, ids or addresses.

**Addresses.** The connection is made like every other of the phone, to whatever address reaches the PC: home
Wi-Fi, Tailscale, or later a direct Wi-Fi between the two. Nothing in it knows which.

**Measured** on one PC (Ryzen 7 7800X3D), with a program in between that adds the delay (there and
back) and holds the line to its speed: `cargo test --release -p tether-sync --test speed -- --ignored --nocapture
--test-threads 1` and the same with `-p tether-link --test shapes`. One file of 200 MB (the old way with fewer
where it takes long), MB/s, to the phone; to the PC it is the same within 3 %.

| there and back | 1 Gbit/s, before | now | 300 Mbit/s, before | now |
|---|---|---|---|---|
| 0 ms | 28.2 | 119.7 | 16.7 | 37.0 |
| 2 ms | 11.1 | 119.4 | 8.8 | 36.9 |
| 5 ms | 6.2 | 119.0 | 5.6 | 36.9 |
| 10 ms | 3.7 | 117.0 | 3.4 | 36.9 |
| 30 ms | 1.4 | 115.8 | 1.4 | 36.6 |

The PC's processor for 1 GB: before 8 to 16 s, now 0.3 to 1.4 s. Allocations for 1 MB: before 1,470 to 2,030, now 77.

What the line could carry, and why there is one connection and not several (MB/s, 1 Gbit/s). **Loss is worked out,
not measured**: a program in between cannot lose a packet of a TCP connection, so it holds each sender to what the
formula of CUBIC (RFC 9438) allows with that loss.

| there and back | lost | 1 stream | 2 streams | 4 streams |
|---|---|---|---|---|
| 0 / 5 / 30 ms | 0 | 125 / 124 / 122 | 125 / 124 / 122 | 125 / 124 / 122 |
| 2 ms | 0.5 % | 5.0 | 10.4 | 20.3 |
| 5 ms | 0.5 % | 3.4 | 6.1 | 12.0 |
| 30 ms | 0.5 % | 1.4 | 2.4 | 4.5 |
| 2 ms | 2 % | 2.0 | 3.9 | 7.8 |
| 5 ms | 2 % | 1.5 | 2.8 | 5.6 |
| 30 ms | 2 % | 0.5 | 1.0 | 1.7 |

Without loss one stream is as fast as four. With real loss more streams would win, by taking a bigger share from
everything else on the network. Wi-Fi sends a lost frame again by itself, so TCP should see little of it at home. If
the log shows much waiting for the network at a low speed on a good signal, several streams are the next thing to try.

What encrypting and copying cost, without a line in between (seconds of processor for 1 GB, sending / receiving):

| | MB/s | sending | receiving |
|---|---|---|---|
| **AES-256-GCM, records of 16 KB, 256 KB at a time** (this way) | 2208 | 0.41 | 0.26 |
| AES-128-GCM | 2095 | 0.39 | 0.24 |
| ChaCha20-Poly1305 | 961 | 0.76 | 0.66 |
| records of 4 KB | 2161 | 0.41 | 0.25 |
| 16 / 64 / 128 / 1024 KB at a time | 981 / 1572 / 2080 / 1651 | 1.00 / 0.53 / 0.45 / 0.46 | 0.63 / 0.37 / 0.26 / 0.31 |
| each record written by itself | 1101 | 0.90 | 0.63 |
| read 4 KB at a time, as rustls does by itself | 1525 | 0.43 | 0.38 |

256 KB are therefore read, encrypted and written at once. AES stays: both the PC and the phone have it in the
processor; only the PC's could be measured here. The release build is made small (`opt-level = "s"`); with 3 a file
went no faster (119.0 MB/s at 5 ms) and encrypting only some 6 % (2334 MB/s).

A small question beside a file (5 ms there and back, middle of 100; 6 ms with no file):

| | 1 Gbit/s | 300 Mbit/s |
|---|---|---|
| file before | 6.1 ms, file 6.3 MB/s | 5.8 ms, file 5.6 MB/s |
| file now, nothing else in use | 33.8 ms, file 118 MB/s | 111.8 ms, file 36.7 MB/s |
| file now, giving way | 13.1 ms, file 101 MB/s | 16.1 ms, file 36.8 MB/s |
