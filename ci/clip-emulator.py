#!/usr/bin/env python3
"""Clipboard sync on an emulator, driven from outside, against a pretend PC.

The app is paired by `ClipPairing`, then replaced by the release build as it ships
(same throwaway key, so the pairing stays) and used through adb only: the share
target, the screens, the permissions, the network going away, the process being
killed and the phone restarting. Only sample texts are used.

    cargo build -p tether-jni --example fake-sync-pc --locked
    (cd android && ./gradlew assembleDebug assembleDebugAndroidTest assembleRelease -PemulatorAbi=true)
    python3 ci/clip-emulator.py --out ci-android --release <release apk signed with the debug key> \
        --debug <debug apk> --test <androidTest apk>
"""

import argparse
import base64
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import time
import traceback
import xml.etree.ElementTree as ET

APP = "app.tether.phone"
RUNNER = f"{APP}.test/androidx.test.runner.AndroidJUnitRunner"
ADB = os.path.join(os.environ.get("ANDROID_HOME", ""), "platform-tools", "adb")


def adb(*args, timeout=120):
    done = subprocess.run([ADB, *args], capture_output=True, text=True, errors="replace", timeout=timeout)
    return done.stdout + done.stderr


def shell(command, timeout=120):
    return adb("shell", command, timeout=timeout)


def wait_for(met, seconds, every=1.0):
    end = time.monotonic() + seconds
    while True:
        got = met()
        if got:
            return got
        if time.monotonic() > end:
            return None
        time.sleep(every)


class Pc:
    """The pretend PC's folder: what it holds, and the files that tell it what to do."""

    def __init__(self, folder):
        self.folder = pathlib.Path(folder)

    def texts(self):
        try:
            return [row["preview"] for row in json.loads((self.folder / "history.json").read_text())]
        except (OSError, ValueError):
            return []

    def requests(self):
        try:
            return int((self.folder / "requests.txt").read_text())
        except (OSError, ValueError):
            return 0

    def has(self, text, seconds=60):
        return bool(wait_for(lambda: text in self.texts(), seconds))

    def copy(self, text):
        part = self.folder / "copy.part"
        part.write_text(text)
        part.rename(self.folder / "copy.txt")


def nodes():
    """What is on the screen: (text, description, centre x, centre y)."""
    shell("rm -f /sdcard/ui.xml; uiautomator dump /sdcard/ui.xml")
    xml = adb("exec-out", "cat", "/sdcard/ui.xml")
    try:
        root = ET.fromstring(xml[xml.index("<?xml"):])
    except (ValueError, ET.ParseError):
        return []
    found = []
    for node in root.iter("node"):
        bounds = re.findall(r"\d+", node.get("bounds", ""))
        if len(bounds) == 4:
            x1, y1, x2, y2 = map(int, bounds)
            found.append((node.get("text", ""), node.get("content-desc", ""), (x1 + x2) // 2, (y1 + y2) // 2))
    return found


def on_screen(part):
    return [n for n in nodes() if part in n[0] or part in n[1]]


def shows(part, seconds=20):
    return bool(wait_for(lambda: on_screen(part), seconds))


def tap(part, seconds=20):
    """Tap the lowest thing saying `part`: the bottom bar rather than a title."""
    found = wait_for(lambda: on_screen(part), seconds)
    if not found:
        return False
    _, _, x, y = max(found, key=lambda n: n[3])
    shell(f"input tap {x} {y}")
    time.sleep(1)
    return True


def running():
    return "ClipService" in shell(f"dumpsys activity services {APP}")


def pid():
    return shell(f"pidof {APP}").strip()


def open_app():
    shell(f"am start -W -n {APP}/.MainActivity")
    time.sleep(2)


def share(text):
    shell(f"am start -W -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT {text} "
          f"-n {APP}/.clip.ShareActivity")


class Report:
    def __init__(self, out):
        self.out = out
        self.failed = 0
        self.lines = []

    def say(self, line):
        print(line, flush=True)
        self.lines.append(line)
        (self.out / "3-clipboard.log").write_text("\n".join(self.lines) + "\n")

    def check(self, what, passed):
        self.say(f"{'PASS' if passed else 'FAIL'}  {what}")
        if not passed:
            self.failed += 1
            name = f"clip-fail-{self.failed}"
            (self.out / f"{name}.png").write_bytes(
                subprocess.run([ADB, "exec-out", "screencap", "-p"], capture_output=True, timeout=60).stdout)
            self.say("      on screen: " + " | ".join(t or d for t, d, _, _ in nodes() if t or d)[:600])
        return passed


def run(report, pc, args):
    check = report.check

    # Without any of the extra permissions: what a person has right after installing.
    open_app()
    check("the service runs once the paired app has been opened", bool(wait_for(running, 30)))
    check("it reaches the PC", bool(wait_for(lambda: pc.requests() > 0, 60)))

    share("shared-from-the-emulator")
    check("a text shared to Tether reaches the PC", pc.has("shared-from-the-emulator"))

    pc.copy("copied-on-the-pc")
    open_app()
    check("the Clipboard tab opens", tap("Clipboard"))
    check("a text copied on the PC is in the phone's history", shows("copied-on-the-pc", 60))
    check("what is missing is said on the screen", shows("Sync setup"))

    # The network goes away and comes back.
    shell("svc wifi disable; svc data disable")
    time.sleep(3)
    share("shared-without-network")
    time.sleep(8)
    check("nothing arrives without a network", "shared-without-network" not in pc.texts())
    check("the service stays", running())
    shell("svc wifi enable; svc data enable")
    check("what waited is sent when the network is back", pc.has("shared-without-network", 90))

    # Copies made in another app, with the permissions adb gives.
    shell(f"pm grant {APP} android.permission.READ_LOGS")
    shell(f"appops set {APP} SYSTEM_ALERT_WINDOW allow")
    shell(f"dumpsys deviceidle whitelist +{APP}")
    shell(f"am force-stop {APP}")
    open_app()
    allowed = tap("Allow one-time access", 30)
    report.say(f"NOTE  Android's log access box: {'shown and allowed' if allowed else 'not shown'}")
    time.sleep(3)
    shell("am start -W -a android.intent.action.SENDTO -d sms:5550100 --es sms_body background-copy-sample")
    time.sleep(5)
    # The field has to have the focus for the keys to reach it: Ctrl+A, then Ctrl+C.
    tap("background-copy-sample")
    time.sleep(2)
    said = shell("input keycombination 113 29; sleep 1; input keycombination 113 31")
    if said.strip():
        report.say("      " + said.strip()[:200])
    arrived = pc.has("background-copy-sample", 30)
    if not arrived:
        # Was it the copying itself? Empty the field and paste.
        shell("input keyevent 67; sleep 1; input keyevent 279")
        report.say(f"NOTE  the other app really copied the text: {shows('background-copy-sample', 5)}")
    check("a copy made in another app reaches the PC with Tether in the background", arrived)
    denials = adb("logcat", "-d", "--uid=1000", "-s", "ClipboardService:E")
    report.say(f"NOTE  Android's refusal lines from uid 1000: {denials.count('Denying clipboard access')}")
    if not arrived:
        report.say("      " + denials[-600:])
    shell("input keyevent KEYCODE_HOME")

    # Nothing that was copied shows up in the app's own log lines.
    uid = re.search(r"userId=(\d+)|appId=(\d+)", shell(f"dumpsys package {APP}"))
    if check("the app's log id is found", uid is not None):
        own = adb("logcat", "-d", f"--uid={uid.group(1) or uid.group(2)}")
        samples = ["shared-from-the-emulator", "copied-on-the-pc", "background-copy-sample"]
        check("no copied text is in the app's log lines", not any(s in own for s in samples))

    # Android kills the process: the service comes back by itself.
    adb("root")
    adb("wait-for-device")
    time.sleep(3)
    before = pid()
    shell(f"kill -9 {before}")
    check("the service is restarted after the process is killed",
          bool(wait_for(lambda: pid() not in ("", before) and running(), 120, 2)))
    seen = pc.requests()
    check("and reaches the PC again without the app being opened",
          bool(wait_for(lambda: pc.requests() > seen, 120, 2)))

    # The phone restarts.
    adb("reboot")
    time.sleep(10)
    adb("wait-for-device", timeout=300)
    booted = wait_for(lambda: shell("getprop sys.boot_completed").strip() == "1", 300, 3)
    check("the emulator started again", booted)
    shell("input keyevent 82")
    check("the service is running after the restart", bool(wait_for(running, 180, 3)))
    seen = pc.requests()
    pc.copy("copied-after-the-restart")
    check("and reaches the PC without the app being opened",
          bool(wait_for(lambda: pc.requests() > seen, 180, 3)))
    check("a notification offers to resume reading copies",
          bool(wait_for(lambda: "Tap to resume" in shell("dumpsys notification --noredact"), 60, 3)))

    # The switch: off means off.
    open_app()
    tap("Allow one-time access", 10)
    tap("Clipboard")
    check("what the PC copied meanwhile is there", shows("copied-after-the-restart", 60))
    tap("Home")
    tap("Settings")
    check("the sync switch is there", tap("Sync with PC"))
    check("the service stops with the switch off", bool(wait_for(lambda: not running(), 30)))
    seen = pc.requests()
    share("shared-while-off")
    time.sleep(8)
    check("nothing is sent while the switch is off",
          pc.requests() == seen and "shared-while-off" not in pc.texts())
    tap("Sync with PC") if on_screen("Sync with PC") else None

    crashes = adb("logcat", "-d", "-b", "crash")
    (report.out / "clip-crashes.txt").write_text(crashes)
    check("the app did not crash", APP not in crashes)


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--out", required=True)
    args.add_argument("--release", required=True, help="the release APK, signed with the debug key")
    args.add_argument("--debug", required=True)
    args.add_argument("--test", required=True, help="the debug build's androidTest APK")
    args.add_argument("--fake", default="target/debug/examples/fake-sync-pc")
    args = args.parse_args()
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    report = Report(out)

    # The emulator's Wi-Fi is its own little network, and the PC is only reachable at
    # 10.0.2.2 behind it. A second address inside the Wi-Fi's subnet stands for "the PC
    # is on this network", which is what the background service looks for.
    wlan = shell("ip -4 -o addr show wlan0")
    report.say("NOTE  " + (wlan.strip() or "no wlan0 address"))
    addresses = ["10.0.2.2"]
    own = re.search(r"inet (\d+\.\d+\.\d+)\.\d+/", wlan)
    if own and own.group(1) != "10.0.2":
        addresses.append(own.group(1) + ".1")

    shell("settings put global hide_error_dialogs 1")
    adb("uninstall", APP)
    adb("uninstall", f"{APP}.test")
    report.say(adb("install", args.debug).strip())
    report.say(adb("install", args.test).strip())
    shell(f"pm grant {APP} android.permission.ACCESS_LOCAL_NETWORK")
    shell(f"pm grant {APP} android.permission.POST_NOTIFICATIONS")

    with tempfile.TemporaryDirectory() as folder:
        fake = subprocess.Popen([args.fake, folder, ",".join(addresses)])
        try:
            qr = pathlib.Path(folder, "qr.txt")
            if not report.check("the pretend PC started", bool(wait_for(qr.is_file, 30))):
                return 1
            code = base64.b64encode(qr.read_bytes()).decode()
            paired = shell(f"am instrument -w -e class {APP}.ClipPairing -e clipQr {code} {RUNNER}", 180)
            if not report.check("the app pairs with the pretend PC", "OK (1 test)" in paired):
                report.say(paired[-1500:])
                return 1
            installed = adb("install", "-r", args.release)
            report.check("the release build installs over it", "Success" in installed)
            adb("logcat", "-b", "all", "-c")
            run(report, Pc(folder), args)
        except Exception:
            report.check("the run finished", False)
            report.say(traceback.format_exc()[-1500:])
        finally:
            fake.kill()
    report.say(f"{report.failed} failed")
    return 1 if report.failed else 0


if __name__ == "__main__":
    sys.exit(main())
