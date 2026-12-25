#!/usr/bin/env python3
"""Clipboard sync, mouse and keyboard, stats and Find my phone on an emulator, driven
from outside, against a pretend PC.

The app is paired by `ClipPairing`, then replaced by the release build as it ships
(same throwaway key, so the pairing stays) and used through adb only: the share
target, the screens, the permissions, the network going away, the process being
killed and the phone restarting. Also "Keys & mouse" and "Stats", and ringing the
phone with its screen off and the app closed. Only sample texts are used.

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

    def input(self):
        """What the phone's mouse and keyboard did: events, and "ended"."""
        try:
            lines = (self.folder / "input.log").read_text().splitlines()
        except OSError:
            return []
        found = []
        for line in lines:
            try:
                found.append("ended" if line == "ended" else json.loads(line))
            except ValueError:
                pass  # Half written.
        return found

    def did(self, seconds=15, **event):
        return bool(wait_for(lambda: event in self.input(), seconds))

    def typed(self):
        """The text the PC would have: what was typed, less what was taken back."""
        text = ""
        for event in self.input():
            if event == "ended":
                continue
            if event["do"] == "text":
                text += event["text"]
            elif event == {"do": "key", "key": "backspace"}:
                text = text[:-1]
        return text

    def switch(self, name, on):
        if on:
            (self.folder / name).write_text("")
        else:
            (self.folder / name).unlink(missing_ok=True)

    def ring(self, number):
        part = self.folder / "ring.part"
        part.write_text(str(number))
        part.rename(self.folder / "ring")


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


def app_uid():
    found = re.search(r"userId=(\d+)|appId=(\d+)", shell(f"dumpsys package {APP}"))
    return found and (found.group(1) or found.group(2))


def screenshot(path):
    path.write_bytes(subprocess.run([ADB, "exec-out", "screencap", "-p"], capture_output=True, timeout=60).stdout)


def alarm_volume():
    """(now, the most) of the alarm stream."""
    said = shell("cmd media_session volume --stream 4 --get")
    found = re.search(r"volume is (\d+) in range \[\d+\.\.(\d+)\]", said)
    return (int(found.group(1)), int(found.group(2))) if found else (None, None)


def ringing():
    """The ringing screen is the one in front."""
    said = shell("dumpsys activity activities | grep -E 'topResumedActivity|mResumedActivity|ResumedActivity:'")
    return "RingActivity" in said


def awake():
    return "mWakefulness=Awake" in shell("dumpsys power | grep mWakefulness=")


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
            screenshot(self.out / f"{name}.png")
            self.say("      on screen: " + " | ".join(t or d for t, d, _, _ in nodes() if t or d)[:600])
        return passed


TYPED = "tethertypedsample"


def open_tab(name):
    open_app()
    # Android may ask about the logs again, over the app.
    tap("Allow one-time access", 3)
    # An open keyboard covers the bottom bar.
    if on_screen("Hide keyboard"):
        tap("Hide keyboard")
        time.sleep(1)
    return tap(name)


def keys_and_mouse(report, pc):
    check = report.check
    check("the Keys & mouse tab opens", open_tab("Keys & mouse"))
    pad = wait_for(lambda: on_screen("Drag to move"), 20)
    if not check("the touchpad is on the screen", pad):
        return
    _, _, x, y = pad[0]

    def moved():
        shell(f"input swipe {x - 200} {y} {x + 200} {y} 300")
        return any(e != "ended" and e["do"] == "move" and e["dx"] > 0 for e in pc.input())

    check("a drag on the pad moves the PC's pointer", wait_for(moved, 30, 2))
    time.sleep(1)
    shell(f"input tap {x} {y}")
    check("a tap on the pad is a left click", pc.did(do="click", button="left"))
    tap("Right click")
    check("the Right click button presses the right button",
          pc.did(do="button", button="right", down=True) and pc.did(do="button", button="right", down=False))

    check("the keyboard can be shown", tap("Show keyboard"))
    time.sleep(3)
    shell(f"input text {TYPED}")
    check("what is typed arrives on the PC", wait_for(lambda: pc.typed().lower().endswith(TYPED), 20))
    screenshot(report.out / "keys-typing.png")
    tap("Esc")
    check("a key press arrives", pc.did(do="key", key="escape"))
    shell("input keyevent 67")
    check("Backspace on the emptied field still reaches the PC", pc.did(do="key", key="backspace"))

    pc.switch("locked", True)
    tap("Left click")
    check("a locked PC is said on the screen", shows("on the lock screen"))
    pc.switch("locked", False)
    tap("Left click")
    check("and the message goes once the PC takes input again",
          wait_for(lambda: not on_screen("on the lock screen"), 20))
    if on_screen("Hide keyboard"):
        tap("Hide keyboard")

    # A button still held when the app is left is let go.
    button = wait_for(lambda: on_screen("Left click"), 10)
    if check("the Left click button is there", button):
        _, _, bx, by = button[0]
        before = len(pc.input())
        finger = subprocess.Popen([ADB, "shell", f"input swipe {bx} {by} {bx} {by} 6000"])
        held = wait_for(lambda: {"do": "button", "button": "left", "down": True} in pc.input()[before:], 10, 0.5)
        check("holding Left click holds the PC's button", held)
        shell("input keyevent KEYCODE_HOME")
        check("leaving the app lets the button go and ends the input session",
              wait_for(lambda: pc.input()[before:][-2:] == [{"do": "button", "button": "left", "down": False}, "ended"],
                       15))
        finger.wait(timeout=30)


def stats(report):
    check = report.check
    check("the Stats tab opens", open_tab("Stats"))
    check("the PC's reading is shown", shows("11.4 of 32 GB used", 30))
    check("with the button to read again", shows("Read again", 5))
    screenshot(report.out / "stats.png")


def find_my_phone(report, pc, uid):
    check = report.check
    # Still pictures: the pulsing rings would keep uiautomator waiting.
    shell("settings put global animator_duration_scale 0")
    # Android 17 may ignore a volume change from a caller with nothing on the screen,
    # the shell included, so it is tried both ways and the start is read back.
    said = [shell("cmd media_session volume --stream 4 --set 2")]
    if alarm_volume()[0] != 2:
        said.append(shell("cmd audio set-volume 4 2"))
    low, most = alarm_volume()
    if not check("the alarm volume starts below the most", low is not None and low < most):
        report.say(f"      {low} of {most}: " + " | ".join(s.strip() for s in said)[:400])
    report.say(f"NOTE  alarm volume before ringing: {low} of {most}")

    def close_and_sleep():
        # Back on Home closes the screen; only the sync service stays.
        open_tab("Home")
        shell("input keyevent KEYCODE_BACK")
        time.sleep(1)
        shell("input keyevent KEYCODE_SLEEP")
        return wait_for(lambda: not awake(), 20)

    check("the app is closed and the screen off", close_and_sleep() and running())
    time.sleep(5)
    pc.ring(1001)
    check("the phone rings: its screen turns on and shows it", wait_for(lambda: ringing() and awake(), 30))
    now, most = alarm_volume()
    check("at full alarm volume", now is not None and now == most)
    players = [line for line in shell("dumpsys audio").splitlines() if f"{uid}/" in line and "USAGE_ALARM" in line]
    if not check("an alarm sound is playing", any("state:started" in line for line in players)):
        report.say("      " + " | ".join(players)[:600])
    hardened = [line for line in shell("dumpsys audio").splitlines() if "AudioHardening" in line and APP in line]
    if not check("Android did not silence anything", not hardened):
        report.say("      " + " | ".join(hardened)[:600])
    check("the screen says who is looking", shows("is looking"))
    screenshot(report.out / "find.png")
    check("Stop ringing stops it", tap("Stop ringing") and wait_for(lambda: not ringing(), 15))
    check("and the alarm volume is as before", wait_for(lambda: alarm_volume()[0] == low, 10))
    time.sleep(10)
    check("the same call does not ring again", not ringing() and alarm_volume()[0] == low)

    check("the screen is off again", close_and_sleep())
    time.sleep(5)
    pc.ring(1002)
    check("a new call rings again", wait_for(ringing, 30))
    check("with a notification too",
          wait_for(lambda: "looking for this phone" in shell("dumpsys notification --noredact"), 15))
    check("it stops by itself after about a minute",
          wait_for(lambda: not ringing() and alarm_volume()[0] == low, 100, 3))

    pc.switch("ring", False)
    shell("settings put global animator_duration_scale 1")
    shell("input keyevent KEYCODE_WAKEUP")
    shell("input keyevent 82")


def run(report, pc, args):
    check = report.check

    # Without any of the extra permissions: what a person has right after installing.
    open_app()
    check("the service runs once the paired app has been opened", bool(wait_for(running, 30)))
    check("it reaches the PC", bool(wait_for(lambda: pc.requests() > 0, 60)))

    share("shared-from-the-emulator")
    check("a text shared to Tether reaches the PC", pc.has("shared-from-the-emulator"))

    pc.copy("copied-on-the-pc")
    # Android shows what was put on the clipboard in a small window over the bottom
    # left corner for a few seconds, where it would take the tap meant for a tab.
    time.sleep(10)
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
    uid = app_uid()
    if check("the app's log id is found", uid is not None):
        own = adb("logcat", "-d", f"--uid={uid}")
        samples = ["shared-from-the-emulator", "copied-on-the-pc", "background-copy-sample"]
        check("no copied text is in the app's log lines", not any(s in own for s in samples))

    keys_and_mouse(report, pc)
    stats(report)
    find_my_phone(report, pc, uid)
    if uid is not None:
        own = adb("logcat", "-d", f"--uid={uid}")
        check("no typed text is in the app's log lines", TYPED not in own.lower())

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
