# Clipboard sync: protocol and phone guide

Protocol version 1. Code: `crates/tether-sync` (rules of both sides), `crates/tether-clip`
(history store). The phone needs no merge logic of its own: it opens a `Store`, runs a
`Replica` on it, and calls the methods below.

## Building the Android half

```rust
// Once. `key` is 32 random bytes that the Android Keystore wraps; never on disk in the clear.
let (mut store, report) = Store::open(history_dir, &KeyProtector::new(&key))?;
store.set_device(Device::Phone);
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
each id in `wanted` call `replica.upload_step(&store, &mut s2, id, &clock)` until it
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
`from_phone` says "Phone" or "PC"; `away` means the content is still on the PC and has a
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

* Every item has two marks, **history** and **saved**, each `{on, at}`: whether it is in
  that tab and when that last changed. The title goes with `saved`. The later `at` wins.
  Both off = deleted; the times are remembered for a year, so a late copy of something
  deleted afterwards does not return.
* The PC decides every merge (its own wins a tie). The phone sends only what it changed
  and takes the PC's state for everything else.
* The same text or picture copied on both sides becomes one item under the PC's id; the
  phone is told to rename (`renamed`).
* Clocks: every message carries the sender's `now`; the receiver shifts all times by
  `own now − sender's now`, and nothing may be later than the receiver's now.
* Cleaning by age or size is each device's own and never deletes on the other.
* Copies made while the sync switch is off never leave their device. Copying something
  already shared again while off moves it up on that device only.
* Text up to 4 MB and pictures up to 10 MB cross by themselves. Pictures up to 64 MB and
  files (up to 8 GB each, 100 per copy) show name and size and wait for Transfer. Only
  plain text crosses, not formatting. Folders cannot be transferred.
* A file may arrive at most 16 MiB bigger than the size announced for it; more is refused
  (`gone` from the PC, `Progress::Gone` on the phone).
* A file arrives under a `.tether-….part` name and gets its own name only when complete,
  never over another file.

## Wire

Each message is JSON inside `Request::Sync { body }` / `Response::Sync { body }` of the
link (TLS 1.3, pinned certificates, paired phones only, home network only). A frame is at
most 64 KiB, so content goes in pieces of at most 45,000 bytes (base64).

Request: `{"v":1,"now":ms,"op":…}`. Answer: `{"now":ms,"re":…}`.

| op | fields | answer (`re`) |
|---|---|---|
| `hello` | | `hello {epoch}`; a new epoch means: send everything again |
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
SHA-256 of `"t"` + text or `"i"` + PNG. Text over 8 KB is not inline: it is a `text` part.
