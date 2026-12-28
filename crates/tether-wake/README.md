# Tether Wake

A small Windows program for a computer that stays on at home. You open its page on your phone over
Tailscale and press "Wake PC", and it wakes your sleeping PC from inside your home network.

**Waking a real PC has not been tested yet.** Try it while you are at home before you rely on it.

## What you need

- Tailscale on the PC, on the phone and on the computer that stays at home, all in the same network
  of yours.
- Wake-on-LAN turned on in the PC: in its BIOS or UEFI and in the settings of its network card. A
  network cable is best. Waking over Wi-Fi often does not work.
- A Windows computer (64-bit) on the same home network as the PC, and always on.
- Tether on the PC. The page says "On" once Tether answers there.

## Set it up

1. Start `tether-wake.exe` on the PC you want to wake and press "Make the file for this PC". It
   writes a second file beside itself, "Tether Wake for" and the name of the PC. This needs no
   administrator rights.
2. Copy the second file to the computer that stays at home, start it there and press "Install".
   Windows asks for administrator rights.
3. The last box shows an address. Open it on your phone and press "Wake PC".

The second file contains the PC's name and network addresses. Do not share or upload it. The
program you downloaded contains nothing about you.

## Remove it

On the computer that stays at home, start either file again and press "Remove". That takes away the
service, the firewall rule and the folder in Program Files.

## Good to know

- The program is not signed, so Windows may warn before it starts.
- Only addresses of Tailscale can reach the page. Everybody who can reach that computer over your
  Tailscale network can press the button.
- If the PC gets another network card or another name, make the file again and start it on the other
  computer. It then offers "Update".

## Build it

On Windows with Rust, Node and Git Bash: `bash ci/build-wake.sh <folder for the program>`.
