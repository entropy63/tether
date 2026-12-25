# Tether: PC 0.8.1 and phone 0.4.3

Tether links a Windows PC and an Android phone over your home network. No account and no cloud.

**PC app**
- Plays your phone's sound on the PC over Bluetooth.
- Keeps a clipboard history, encrypted on the PC, with search (words in pictures too).

**Phone app**
- Shares the clipboard and files with the PC, both ways.
- Turns the phone into a touchpad and keyboard for the PC, with power buttons, PC stats and Find my phone.

## New since PC 0.6.0 and phone 0.3.2
- Ctrl, Win, Alt, Shift and Start on the phone's Keys tab.
- The PC's app volumes on the phone.
- The PC controls the phone's sound: play, pause, next, previous, volume, mute.
- Pasting from the history rarely gets lost now, even with a download manager or a remote desktop reading each copy.
- Enter in the history should no longer be ignored now and then.
- A Reconnect button for when the phone's sound goes silent.
- The lights switch no longer brings up SignalRGB's window.
- A folder button on received files, and "copied" is shown once.
- Uninstalling says what stays, and its box removes everything.

## Install
1. **PC first.** Run `Tether_0.8.1_x64-setup.exe` over the old version. History, settings and phones stay. If it asks about removing the firewall rule, answer No.
2. **Phone.** Install the APK over the old app. No new pairing.
3. The home network must be set to **Private** in Windows.
4. A phone that never had Tether needs one step from a computer with a USB cable, so that copies made in other apps reach the PC: `adb shell pm grant app.tether.phone android.permission.READ_LOGS`.

## Known limits
- A paste from the history can still get lost, rarely, if another program is reading the clipboard at that moment. Press the shortcut and choose it again.
- A paste from the history takes about a quarter of a second.
- The PC installer is not signed. If Windows warns: More info, then Run anyway.
- After each restart or update of the phone app, Android asks again: tap "Tap to resume clipboard sync", then "Allow one-time access".
- Keys cannot be sent to the PC's lock screen or to windows run as administrator, and Ctrl+Alt+Del cannot be sent at all.
- The fix for silent phone audio is not proven; if it happens, press Reconnect.
- The lights switch needs SignalRGB.
- Some of what is new has not been tried on a real phone and PC yet.
