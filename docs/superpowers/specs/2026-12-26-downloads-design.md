# Downloads: the PC's downloads on the phone

26 December 2026. The outline is approved; this text is for the owner to review. Nothing of it is built.
Order: after phone 0.8.0 and PC 0.11.0. Planned as phone 0.9.0 and PC 0.12.0, with a new build of Gopeed Custom.
The present build of Gopeed Custom was tried on Windows 11 on the same day; what that showed is in section 9.

## 1. What is wanted

1. See the PC's downloads on the phone: name, progress, speed, time left, state.
2. Pause, go on, try again, remove, unpack.
3. Send a link, a magnet or a .torrent file from the phone to the PC, also by sharing from the browser.
4. Sleep or shut down when all is finished, as in Gopeed Custom's own window.
5. Hear on the phone that a download has finished.

**Not included:** a download engine inside Tether; the official Gopeed; Gopeed's settings, extensions and scripts from the phone; taking over sign-ins or cookies from the phone's browser; watching a file while it downloads.

## 2. How the parts talk

    phone  <- Tether's encrypted link ->  Tether on the PC  <- pipe inside Windows ->  Gopeed Custom

Three ways were looked at:

| Way | For | Against |
| --- | --- | --- |
| **A. Gopeed Custom's own pipe (chosen)** | No port, no key, nothing to set up; web pages cannot reach it | A small change in our Gopeed build; not for the official one |
| B. Gopeed's web interface | Works with the official Gopeed too | Has to be switched on, has no key unless one is set, and any web page can then use it |
| C. An engine in Tether | One program | Months of work to match what Gopeed does already |

The pipe's present door gives everything, also settings that run programs. So Gopeed Custom gets a **second, narrow door** for Tether with only the actions of section 3, and Tether checks each of them again. What is not on the list does not exist for the phone.

Tether keeps its connection to the pipe open between questions. When told to close it after an answer, Gopeed Custom drops the pipe at once and the answer is lost.

- Gopeed Custom: the pipe refuses other computers and a second owner of its name. Names in any alphabet arrive whole.
- Tether checks that the program behind the pipe is the Gopeed Custom it knows. The first time, the person confirms it on the PC.

## 3. What the phone can ask

| Action | Rules |
| --- | --- |
| List | Active ones live; finished ones in pages of 50, newest first |
| Pause, go on, try again | One download by its number, never "all". One that waits for its turn can be paused too |
| Remove from the list | A finished download only; the file stays |
| Remove and delete the file | A finished download; asked on the phone first. The file goes to the Recycle Bin, or stays if it cannot |
| Cancel | An unfinished download; asked on the phone first. It leaves the list and what has arrived goes to the Recycle Bin, or stays if it cannot |
| Look at a link, magnet or .torrent | Only `http`, `https`, `magnet` and torrent data; at most 8 KB of address, 4 MB of torrent. Answer: name, size, files. Can be cancelled |
| Download what was looked at | Folder from the PC's list, files by their number |
| Unpack, unpack and delete | As in Gopeed Custom, with a password if one is needed. The password is not kept |
| When all finish: nothing, sleep, shut down | As in Gopeed Custom: 60 seconds with Cancel on the PC; the phone shows it and can cancel too |

The phone never sends a path or a file name. The PC offers the folder set in Gopeed Custom and the last five used.
What Gopeed keeps of a link (cookies, headers) never leaves the PC. Links are not written to Tether's log.

Gopeed's own "delete with files" is not used: it deletes for good, and for a torrent the whole folder. The narrow door moves to the Recycle Bin only the files that belong to the download, and leaves a folder that still holds anything else.

The narrow door also says **why** something failed, which the present one does not: neither the list nor the details give a reason.

## 4. On the phone

- **Home:** a card "Downloads" with how many are active, how far and how fast. Only when the PC has it switched on.
- **Page:** active ones first, then finished ones. One button to pause or go on; a tap opens the rest. "Add download". One line for what happens when all finish.
- **Adding:** paste or share. The PC looks at it first, so the name, size and a torrent's files are seen before anything starts.
- **Sharing from the browser:** for a link, a magnet or a torrent Tether asks "Download on My-PC" or "Send to the clipboard". Everything else goes to the clipboard as today. Tether can be chosen for magnet links and .torrent files.
- **Finished:** one notification without the file's name, as all of Tether's. It uses the connection that clipboard sync holds anyway: so not with sync off, and not on mobile data with the screen off.
- **Names:** a long one loses its middle, so that its ending stays; one in Arabic keeps its ending in the right place.
- **What the PC cannot say is not made up:** without a size there is no bar and no time left, only what has arrived and how fast. The card's percentage counts only downloads with a known size.
- **A torrent that still uploads after it has finished** stands under Finished with "Uploading" and can be paused.
- **Unpacking** cannot be paused. "Unpack" is offered only where the PC says the file can be unpacked. A wrong or missing password is asked for in the same sheet.
- **When all finish:** while the 60 seconds run, the page shows them with Cancel at its top.
- **Folders:** up to six, three to a row.
- **Going on, one at a time:** where Gopeed Custom allows fewer downloads at once than there are, "Go on" puts that one first and the one that ran waits. The page then shows "Waiting", not an error.
- **After a restart of the PC** unfinished downloads are paused, with what they had. The page shows them as paused and "Go on" continues from there.
- **Not found:** a link that is dead is refused when the PC looks at it, with the reason, before anything is added.
- **Quiet states:** nothing there yet; Gopeed Custom not running, with "Start it"; switched off on the PC.

A link that needs a sign-in does not work from the PC. Then Tether says that the PC got a web page instead of a file, before anything is downloaded.

## 5. On the PC

A switch in Tether's window, "Downloads on your phones", off at first, and a line that says whether Gopeed Custom was found. "Start it" from the phone starts it without a window.

## 6. Cost

- With the page open: one question a second to Gopeed Custom, only changed lines to the phone.
- Page closed, something downloading, and a phone that wants the notification: one question every 15 seconds.
- Otherwise nothing runs.
- Gopeed Custom itself, measured with nothing downloading: 312 MB of its own memory with the window open and 0.25 % of one processor core; 369 MB and 0.55 % with the window closed to the tray, measured after more downloads, so the two are not a fair comparison. Closing the window gives nothing back. Making that smaller is a job of its own and not part of this.

## 7. Older versions

An older phone or PC sees nothing of it. The official Gopeed is not touched by Tether.

## 8. Moving over from the installed Gopeed

By the owner's choice, once the first try is good: both programs closed, a copy of the old data kept, its `storage` folder copied over, then "Use for browser downloads and magnet links" switched on in Gopeed Custom. The old one can be used again at any time.

## 9. Stages

| Stage | What | Seen by |
| --- | --- | --- |
| 1 | Try the present build of Gopeed Custom from a test folder | Done, see below |
| 2 | Narrow door in Gopeed Custom: the list above, the reason of a failure, the Recycle Bin. And a fix: a torrent's name must not lead out of its folder | Tests in Go |
| 3 | PC: the pipe, the switch, the messages | Rust tests with a pretend Gopeed |
| 4 | Phone: card, page, adding | Tests and pictures |
| 5 | Sharing, magnets, .torrent files, "finished" | Tests, then the real phone |
| 6 | Everything together, moving over | Owner |

Gopeed Custom is built by GitHub from the public fork, so each new build needs a push there; or with Go and Flutter installed on this PC (about 3 GB, to be checked).

**What stage 1 showed:**

- Works: downloading, Arabic names on the disk and in the window, pause and go on with the same bytes at the end, choosing a torrent's files in the same window, unpacking beside what is there without overwriting, asking for a password again after a wrong one, going on with the window closed.
- A waiting download can be paused, and pausing the running one lets the waiting one start.
- A file has its full size on the disk from the start. So its size there says nothing about progress, and a removed half file takes the full room. That is why an unfinished one is cancelled together with its file.
- "Unpack and delete" kept a broken archive and removed a good one only after unpacking.
- When the program was ended suddenly in the middle, the download came back paused with what it had.
- The official Gopeed beside it, its settings and its links were unchanged.

**Not shown yet, each with a test of its own in its stage:** moving a torrent's folder to the Recycle Bin; a real torrent with other people; sleep and shut down; taking over browser downloads; opening the window again from the tray icon.

## 10. Tests

Written before the code. Among them: a phone that asks for something not on the list; a number that does not exist; Arabic names; 500 downloads; a slow or dead Gopeed while volume and power still answer at once; a switch turned off while the page is open; a link with a name like `..\..`; a magnet that never finds anybody; a cancelled torrent whose folder holds other files; an answer read after the pipe closes; two phones at once.
