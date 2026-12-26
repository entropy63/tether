#!/usr/bin/env bash
# Before a release APK is installed: does Android's own checker accept every class in it?
# The shrinker once made a class that the phone refused to load, and only that phone said so.
# Usage: bash ci/verify-apk.sh <apk>...   Needs a phone over USB, and adb (ADB, default "adb").
# The APK is only read as a file. Nothing is installed, and the copies are removed.
export MSYS_NO_PATHCONV=1; A=${ADB:-adb}; D=/data/local/tmp/tether-verify; bad=0
local_path() { if command -v cygpath >/dev/null; then cygpath -w "$1"; else echo "$1"; fi; }
[ $# -gt 0 ] || { echo "no APK named"; exit 2; }
"$A" -d shell "rm -rf $D; mkdir -p $D" || exit 2
for f in "$@"; do n=$(basename "$f")
  "$A" -d push "$(local_path "$f")" "$D/$n" >/dev/null 2>&1 || { echo "$n: could not be copied"; bad=1; continue; }
  t=$("$A" -d shell "date '+%m-%d %H:%M:%S.000'" | tr -d '\r')
  o=$("$A" -d shell "cd $D && /apex/com.android.art/bin/dex2oat64 --dex-file=$n --oat-file=$n.oat --instruction-set=arm64 --compiler-filter=verify -j4 2>&1; echo exit \$?" | tr -d '\r'); sleep 1
  l=$("$A" -d logcat -d -T "$t" 2>/dev/null | tr -d '\r' | grep dex2oat64)
  e=$(echo "$l" | grep -E "Verification error in|failed to verify|rejected" | sed 's/.*dex2oat64: //' | sort -u)
  c=$(echo "$l" | grep -c "dex2oat took"); echo "$n: $(echo "$o" | tail -1), checker ran $c time, faults $(echo -n "$e" | grep -c .)"
  [ -n "$e" ] && { echo "$e" | cut -c1-200 | head -6; bad=1; }
  { [ "$c" -ge 1 ] && echo "$o" | grep -q "exit 0"; } || bad=1
done
"$A" -d shell "rm -rf $D"; exit $bad
