# Testing "Tether copy test" on the phone (about 5 minutes)

It asks for no permission and has no internet access. It notes only the time and
length of each copy, never the text. Tether is not touched.

## Install (over USB, so Android does not mark it "restricted")
    adb install --user 0 TetherCopyTest.apk

## On the phone
1. Open "Tether copy test" and tap "Open accessibility settings". Turn
   "Tether copy test" on (it may be under "Installed apps").
2. Copy something in three or four apps: by selecting text, with a "Copy" button
   (a link in the browser), and from a share menu. After each one, open the test
   app: it should say "The last copy was noticed."
3. Copy once while the keyboard is open. Does the keyboard stay open?
4. Open your banking apps. Does any of them complain?
5. Restart the phone, copy once, and open the test app: still noticed?
6. Send a screenshot of the test app's list.

## Afterwards
    adb uninstall app.tether.copyprobe
