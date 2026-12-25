# Local checks on a Windows PC

For a PC in daily use, in place of GitHub's build machines. They test the delivered
installers in `ci/fixtures/`; nothing is built.

    powershell -ExecutionPolicy Bypass -File ci\local\run.ps1 -Look            # would it start here? changes nothing
    powershell -ExecutionPolicy Bypass -File ci\local\run.ps1 -Check upgrade   # 0.1.0 to 0.6.0, about 10 minutes
    powershell -ExecutionPolicy Bypass -File ci\local\run.ps1 -Check smoke     # the app tests, about 20 minutes
    # the same two against 0.6.2 or 0.7.0: add -Version 0.6.2 or -Version 0.7.0 (any lost paste then fails the run)
    powershell -ExecutionPolicy Bypass -File ci\local\run.ps1 -Check leftovers -Yes   # what each version's uninstall leaves
    powershell -ExecutionPolicy Bypass -File ci\local\run.ps1 -Cleanup         # only after a run that was killed

`-Yes` skips the question (it then refuses if the keyboard or mouse was used in the last
minute). Results: `local-results\<check>\report.txt`, with pictures of Tether's own windows.

## What a run takes over

The mouse, the keyboard, the clipboard and the screen's focus. Leave the PC alone and
unlocked while it runs. If another window takes the focus, the run stops without pressing
anything there, cleans up and says so.

## What it never does

It does not start on a PC where Tether is installed, running or has data. It removes only
what it added, stops only the Tether it started, keeps your clipboard in memory and puts it
back, and does not restart Explorer, change the firewall, the network or the theme, or
sleep or shut down. It does not clear Windows' clipboard history. Test copies are marked to
stay out of it, except one picture of the words "Invoice from the orchard".

Some formats on your clipboard may not survive being saved and put back (text, pictures and
copied files do).

## Left out on a PC in daily use

Sync with a pretend phone and the pairing code (both make Windows' firewall ask and add
rules), Win+V opening Tether (needs Explorer restarted), light theme screenshots.

## ci-tool.exe

The smoke test's helper (fills a history, turns Win+V on), cross-built on Linux from
`crates/tether-win/examples/ci-tool.rs` of branch `pc-0.6.2`, built for `x86_64-pc-windows-gnullvm`; hash beside it.
