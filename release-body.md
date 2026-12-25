# Tether: PC 0.9.4 and phone 0.6.2

Tether links a Windows PC and an Android phone over your home network. No account and no cloud.

## New since PC 0.8.1 and phone 0.4.3

**Phone**
- Copies reach the PC without Android's log access box, if you turn on "Tether: notice copies" under Accessibility (optional).
- Small home screen widgets with one or two buttons of your choice.
- Switch phone sound and clipboard sync from Quick Settings and from the notification.
- Settings is now a tab of its own.

**PC and phone together**
- TV mode options: what the screen, the lights and the sound do. Each can be left alone.
- Live stats for the processor, memory, network, every graphics card and every disk.

**PC**
- A new try at phone sound that stays silent after a reconnect.
- Switching TV mode off puts the lights back as they were, instead of always turning them on.

## Install
1. **PC first.** Run `Tether_0.9.4_x64-setup.exe` over the old version. History, settings and phones stay. If it asks about removing the firewall rule, answer No.
2. **Phone.** Install `Tether-0.6.2.apk` over the old app. No new pairing.
3. The home network must be set to **Private** in Windows.
4. So that copies made in other apps reach the PC, turn on **Tether: notice copies** (Settings > Copy check > Open Accessibility). If Android calls it a restricted setting: App info > three dots > Allow restricted settings.

## Known limits
- With "notice copies" on, a copy is only noticed when Android shows its "Copied" message. For others, open Tether, share to Tether or use the tile.
- Without it, Android asks for log access again after each restart or update of the phone app. That way also needs one step from a computer: `adb shell pm grant app.tether.phone android.permission.READ_LOGS`.
- If sync does not come back after an update of the phone app, open Tether once.
- The fix for silent phone sound is not proven yet. If it happens, press Reconnect.
- Processor temperature is not shown: it would need a driver.
- A paste from the history can still get lost, rarely, and takes about a quarter of a second.
- Keys cannot be sent to the PC's lock screen or to windows run as administrator, and Ctrl+Alt+Del cannot be sent at all.
- The PC installer is not signed. If Windows warns: More info, then Run anyway.
- The lights switch needs SignalRGB.
- Some of what is new has not been tried on a real phone and PC yet.
