# Tether Wake

A small Windows program for a computer that stays on at home. When your phone asks for it over
Tailscale, it wakes your sleeping PC from inside your home network.

There are two ways to use it:

- **In Tether on the phone** (0.14.0 or later): Settings, "Wake through another computer". Enter the
  address that Tether Wake shows, or that computer's name in Tailscale. Tether's own Wake button then
  works away from home too.
- **By its page:** open the same address in the phone's browser and press "Wake PC".

**Nobody has woken a real PC with it yet.** Installing it, its service, its boxes and the way from a
real phone over Tailscale are not tested either, only its parts on one computer. Try it before you
rely on it: while you are at home, let the PC sleep, turn the phone's Wi-Fi off, leave Tailscale on
and press Wake. If that does not wake the PC, its power button does.

## What you need

- Tailscale on the PC, on the phone and on the computer that stays at home, all in the same network
  of yours.
- Wake-on-LAN turned on in the PC: in its BIOS or UEFI and in the settings of its network card. A
  network cable is best. Waking over Wi-Fi often does not work.
- A Windows computer (64-bit) on the same home network as the PC, always on and not sleeping.
- Tether on the PC. The page says "On" once Tether answers there.

## Set it up

1. Start `tether-wake.exe` on the PC you want to wake and press "Make the file for this PC". It
   writes a second file beside itself, "Tether Wake for" and the name of the PC. This needs no
   administrator rights.
2. Copy the second file to the computer that stays at home, start it there and press "Install".
   Windows asks for administrator rights. If nothing seems to happen, look for a blinking shield in
   the taskbar.
3. The last box shows the address for your phone. "Copy address" copies it. Enter it in Tether or
   open it in the phone's browser, as above.

The second file contains the PC's name and network addresses. Do not share or upload it. The
program you downloaded contains nothing about you.

## Update it

The box, the page and the file's properties show the version. The address for your phone stays the
same, so nothing has to be changed on the phone.

- **From the first version, of 27 December 2026,** and whenever the PC got another network card, name
  or address: make the file again on the PC (step 1), copy it over, start it and press "Update".
- **From the one of 28 December 2026 or later:** the downloaded program is enough. Start it on the
  computer that stays at home and press "Update". It goes on waking the same PC.

If an update does not work, the old version is put back.

## Remove it

On the computer that stays at home, start either file again and press "Remove". That takes away the
service, the firewall rule and the folder in Program Files.

## Good to know

- The program is not signed, so Windows may warn before it starts.
- It listens only on that computer's Tailscale address, port 47830, and answers only Tailscale
  addresses. Its rule in Windows Firewall lets nothing else in.
- Everybody who can reach that computer over your Tailscale network can press the button, also people
  you share it with. They can wake the PC and see its name and whether it is on, nothing more.
- It runs under an account of Windows with next to no rights, and does nothing while nobody asks.

## Build it

On Windows with Rust, Node and Git Bash: `bash ci/build-wake.sh <folder for the program>`.
