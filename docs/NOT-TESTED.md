# Not tested (needs the real PC and phone)

The reconnect rules are tested against a fake Bluetooth layer. None of this has met
real Bluetooth hardware:

- The phone's sound actually playing on the PC.
- Listing the paired phone in the drop-down.
- Connecting by itself after a restart, after sleep, and after walking out of range.
- Whether Windows reports "phone nearby" (if not, the retry timer still reconnects,
  at most 2 minutes late).
- What Windows answers when another receiver app already holds the phone. Tether shows
  the "close the other app" advice only when Windows says "denied".
- Music buttons and a volume bar are not built; they wait for a test.
