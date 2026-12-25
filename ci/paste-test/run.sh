#!/bin/sh
# usage: ci/paste-test/run.sh [other program] [target] [rounds]
#   other program: none | fdm | late | parsec | svchost | laptop (late burst, parsec
#   and svchost together) | "<wait ms> <hold ms>"
#   target: reads | nowindow (reads the clipboard without giving a window)
# Needs wine64, xvfb, openbox and the x86_64-pc-windows-gnu target. Good output is
# "0 lost, 0 wrong"; a paste that arrives twice counts as wrong.
# The emulator only: it says nothing about real programs' timing on real Windows.
set -eu
cd "$(dirname "$0")"
other=${1:-laptop} target=${2:-reads} rounds=${3:-300}
cargo build --release --target x86_64-pc-windows-gnu
bin=$PWD/target/x86_64-pc-windows-gnu/release
export HOME="$(mktemp -d)" WINEDEBUG=-all
unset WINEPREFIX TMPDIR
wine=$(command -v wine64 || echo /usr/lib/wine/wine64)
server=$(command -v wineserver64 || echo /usr/lib/wine/wineserver64)
OTHER="$other" TARGET="$target" ROUNDS="$rounds" BIN="$bin" WINE="$wine" SERVER="$server" \
  xvfb-run -a -s "-screen 0 1280x800x24" sh -c '
    openbox >/dev/null 2>&1 & wm=$!
    "$WINE" wineboot -i >/dev/null 2>&1; "$SERVER" -w
    sleep 1
    "$WINE" "$BIN/target.exe" "$TARGET" >/dev/null 2>&1 & sleep 5
    if [ "$OTHER" != none ]; then "$WINE" "$BIN/hog.exe" $OTHER >/dev/null 2>&1 & sleep 2; fi
    echo "other program: $OTHER, target: $TARGET"
    "$WINE" "$BIN/harness.exe" "$ROUNDS" 2>/dev/null | tr -d "\r" | tail -4
    "$SERVER" -k; "$SERVER" -w; kill $wm
  '
