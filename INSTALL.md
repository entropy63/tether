# Install Tether: PC 0.6.0 and phone 0.3.1

For a Claude session on **A-PC** (the desktop, not the laptop ALI-PC), with Ali next to the phone.
The session runs every command. Ali only taps on the phone and presses Allow on the PC.
Do this only when Ali has asked for the install. Then run `CHECKLIST.md`.

Rules for the session:

- Do the steps in order. If a check does not show what is written, stop and tell Ali what it showed.
- Never uninstall Tether from the phone or the PC without Ali's yes: it deletes the pairing and any
  history kept only there.
- Change nothing that is not in this file.
- Commands are for Windows PowerShell.

## 0. The files

Copy both to `C:\Users\Ali\Downloads\tether-install\` on A-PC.

| File | From the project folder | SHA-256 |
|---|---|---|
| `Tether_0.6.0_x64-setup.exe` | `tether/0.6.0/` | `b3f32f79180bf2392744b4c25071f22197de6803069b2208727979ecc0ad9401` |
| `Tether-0.3.1.apk` | `tether/phone-0.3.1/` | `723d2f53d07f4ee3b335dafbc58e07e196aca9c78d006e0ea4f65a5c338ca8da` |

```
cd "$env:USERPROFILE\Downloads\tether-install"
Get-FileHash *.exe,*.apk -Algorithm SHA256 | Format-List Path,Hash
```

Check: both hashes match the table.

## 1. Phone ready (Ali)

Settings, Security and privacy, **Auto Blocker: off**. Developer options, **USB debugging: on**.
Plug the phone into A-PC with a cable and leave it unlocked. If the phone asks "Allow USB
debugging?", tick "Always allow from this computer" and tap Allow.

## 2. adb

```
$adb = (Get-Command adb -ErrorAction SilentlyContinue).Source
if (-not $adb) { $adb = Get-ChildItem "$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe", "$env:USERPROFILE\Downloads\platform-tools\adb.exe", "C:\platform-tools\adb.exe" -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName }
$adb
& $adb devices
& $adb shell getprop ro.product.model
```

Check: one device, marked `device`; the model starts with `SM-S918` (Galaxy S23 Ultra).

- `$adb` empty: adb was on A-PC on 24 December. Search for `adb.exe`; if it is gone, ask Ali before
  downloading Google's "SDK Platform-Tools for Windows".
- `unauthorized`: Ali taps Allow on the phone.
- No device: Auto Blocker is still on, or the cable only charges.

Each PowerShell window needs `$adb` set again.

## 3. PC app

See what is there, then install over it. Settings and history stay.

```
$exe = "$env:LOCALAPPDATA\Tether\tether.exe"
if (Test-Path $exe) { (Get-Item $exe).VersionInfo.ProductVersion }
Stop-Process -Name tether -ErrorAction SilentlyContinue
Start-Process "$env:USERPROFILE\Downloads\tether-install\Tether_0.6.0_x64-setup.exe" -ArgumentList '/S' -Wait
(Get-Item $exe).VersionInfo.ProductVersion
([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
```

Check: the version is `0.6.0`. A silent install asks nothing, keeps settings and history, and leaves
the firewall rule. If Ali runs the installer by hand instead: keep the app data, and answer No if
asked to remove the firewall rule.

Start Tether. **If the last line said `True`, this window runs as administrator: do not start Tether
from it** (Tether then refuses keyboard and mouse from the phone). Ali opens it from the Start menu
instead. If it said `False`:

```
Start-Process $exe
Start-Sleep 5; Get-Process tether
```

Check: a `tether` process is listed and its icon is by the clock.

Way back: Windows Settings, Apps, Tether, Uninstall. Answer Yes about the firewall rule only when
removing Tether for good. To return to an older Tether, run its installer afterwards.

## 4. Phone app

```
& $adb shell pm list packages --user 0 app.tether.phone
& $adb shell "dumpsys package app.tether.phone | grep versionName"
& $adb install --user 0 -r "$env:USERPROFILE\Downloads\tether-install\Tether-0.3.1.apk"
& $adb shell "dumpsys package app.tether.phone | grep versionName"
```

The first two lines show an older Tether, or nothing. `--user 0` keeps the app out of Dual Messenger
and the other profiles.

Check: `Success`, then `versionName=0.3.1`.

- `INSTALL_FAILED_UPDATE_INCOMPATIBLE`: the phone has a test build of Tether. Ask Ali
  before removing it (`& $adb uninstall app.tether.phone`), then install again.

Way back: `& $adb uninstall app.tether.phone`.

## 5. Three permissions that need the computer

```
& $adb shell pm grant --user 0 app.tether.phone android.permission.READ_LOGS
& $adb shell appops set --user 0 app.tether.phone SYSTEM_ALERT_WINDOW allow
& $adb shell dumpsys deviceidle whitelist +app.tether.phone
```

Checks, one for each line:

```
& $adb shell "dumpsys package app.tether.phone | grep 'READ_LOGS: granted'"
& $adb shell appops get --user 0 app.tether.phone SYSTEM_ALERT_WINDOW
& $adb shell "dumpsys deviceidle whitelist | grep app.tether.phone"
```

Expected: `granted=true`; `SYSTEM_ALERT_WINDOW: allow`; a line naming `app.tether.phone`.

What they do: notice copies made in other apps; read them, and show Stop when the PC rings; keep
Android from stopping sync.

Way back:

```
& $adb shell pm revoke --user 0 app.tether.phone android.permission.READ_LOGS
& $adb shell appops set --user 0 app.tether.phone SYSTEM_ALERT_WINDOW default
& $adb shell dumpsys deviceidle whitelist -app.tether.phone
```

Now restart the app, so that it gets the log permission:

```
& $adb shell am force-stop app.tether.phone
& $adb shell am start -n app.tether.phone/.MainActivity
```

## 6. Pair (Ali)

Both devices must be on the home network. If Tether on the phone already shows the PC's name and
"On", skip to the check.

1. PC: Tether, Settings, **Phones**, press **Allow and show the code** (later it reads "Show the
   code").
2. Windows asks for permission to add a firewall rule. Ali should know what it is before saying
   yes: it is called "Tether phone link", lets incoming connections reach the Tether program only,
   on private networks only, from devices on the same network only. If the Phones page says the
   network is Public, stop and ask Ali.
3. Phone: allow local network and camera, scan the code, then tap **Pair**.
4. PC: press **Allow**.
5. Phone: when it asks to "access all device logs", tap **Allow one-time access**. It may ask when
   the app is next opened instead.
6. Phone: on the Clipboard tab, if "Sync setup" still lists something, allow it (notifications is
   usually the one left).

Check: the phone's Home tab says On with the PC's name, and the Clipboard tab says Synced.

```
& $adb shell "dumpsys activity services app.tether.phone | grep ClipService"
```

Expected: at least one line (the sync service is running).

Way back: PC, Settings, Phones, Remove; phone, Tether's settings, Remove this PC.

## 7. Checks over the cable

Do these while USB debugging is still on. The Android 17 emulator ran this exact build
(`tether/phone-0.3.1/emulator-test.txt`), so these are for what only the real phone can show.
Set `$adb` again if this is a new window.

**a. No crash since the install.**

```
@(& $adb logcat -b crash -d | Select-String 'app.tether.phone').Count
```

Expected: `0`. If not, tell Ali the number and the lines that name `app.tether.phone`.

**b. It comes back by itself after an update.** No emulator has run this. Do not open Tether and do
not force-stop it between these lines. Installing the same file again keeps the pairing, the history
and the permissions.

```
& $adb install --user 0 -r "$env:USERPROFILE\Downloads\tether-install\Tether-0.3.1.apk"
Start-Sleep 30
& $adb shell "dumpsys activity services app.tether.phone | grep ClipService"
& $adb shell "dumpsys package app.tether.phone | grep 'READ_LOGS: granted'"
```

Expected: `Success`, at least one `ClipService` line, and `granted=true`. If there is no
`ClipService` line, tell Ali: opening Tether starts it, and it is a fault to fix, not a reason to
stop. When Tether is next opened, Ali allows the log box if Android asks.

**c. It comes back after a restart.** Only if Ali says yes to restarting the phone now.

```
& $adb reboot
& $adb wait-for-device
```

Ali unlocks the phone. Wait a minute, then:

```
& $adb shell "dumpsys activity services app.tether.phone | grep ClipService"
```

Expected: at least one line, with Tether not opened.

## 8. Close up (Ali)

Developer options: **Revoke USB debugging authorisations**, then **USB debugging: off**. Security
and privacy: **Auto Blocker: on**. Unplug. The three permissions stay, also after a restart.

Delete `C:\Users\Ali\Downloads\tether-install\` if Ali wants.

## About later updates

`Tether-0.3.1.apk` is signed with Ali's release key (`tether/signing/`). Later versions signed with
the same key install over it: the pairing, the history and the permissions stay.
