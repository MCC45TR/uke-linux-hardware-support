# USB connections on Uke Linux

Use a data cable with the tablet in device mode. Unlock the tablet, then
open the USB settings in Uke Control or the USB selector in the Plasma
widget. If another service owns the port, stop its sharing session first.
The existing USB protection and charge-only policy take priority.

## Profiles

| Selection | What the computer gets |
| --- | --- |
| `charge` | Stops the current Uke USB session |
| `mtp` | Files in the selected folder, initially `~/USB` |
| `ptp` | Read-only photo and video selection in that folder |
| `adb` | USB debugging with a computer key and a Fedora user shell |
| `serial` | CDC ACM serial login |
| `ethernet`, `tether` | Link-local or shared NetworkManager USB network |
| `midi`, `audio` | USB MIDI or UAC2 interface. Select routes in the audio session |
| `webcam` | UVC interface. Start the source separately in the video tools |
| `hid` | USB keyboard endpoint. No automatic input forwarding |
| `disk` | A single read-only ISO file from the home directory |

Combine up to four functions with `+`. MTP and PTP use one interface.
Choose one network mode. Disk mode runs alone. Available endpoints on
the tablet may further limit combinations. A profile switch interrupts
transfers. Eject storage and finish writes before switching.

## Permissions

The local unlocked session can switch modes. The first MTP, PTP or disk
request requires account authentication. The grant stays in memory for
this connection. Locking pauses sharing. Unplugging, changing sessions,
restarting the service or changing the shared folder or image ends the
grant. Leave SELinux enforcing. The service requires a kernel that
supports the configfs single_connection attribute.

**ADB gives the computer your user account's command access.** Its shell
can read or change files outside the shared folder. Enable it only on a
trusted computer. Compare the displayed SHA-256 fingerprint with the
computer's key before allowing it once or remembering it. On the computer,
for the default key, use

```sh
cut -d' ' -f1 ~/.android/adbkey.pub | base64 -d | sha256sum
```

The widget allows one connection. Manage remembered computers in Uke
Control. To reject an unfamiliar key, switch off ADB. A remembered key
does not start sharing automatically. ADB does not listen on a network
address. A restart request from the computer requires approval on the tablet.

## Commands on the tablet

```sh
ukectl usb capabilities
ukectl usb mode mtp+adb
ukectl usb serial on
ukectl usb profile save work
ukectl usb profile list
ukectl usb profile load work
ukectl usb default mtp
ukectl usb mode default
ukectl usb diagnose
ukectl usb trusted list
ukectl usb adb off
ukectl usb mode charge
```

With sharing stopped, use `ukectl usb share Pictures` to select the
existing ~/Pictures directory or `ukectl usb image demo.iso` to select
~/demo.iso. Names use letters, digits, underscores or hyphens with up to
32 characters before the ISO extension. To forget the remembered computers
and stop sharing, use `ukectl usb trusted revoke all`.

## Commands on the computer

```sh
adb devices
adb shell uname -s
adb push example.txt /sdcard/example.txt
adb pull /sdcard/example.txt received.txt
```

The ADB file service maps /sdcard to the selected folder. Use one file at
a time with a new name, up to 1 GiB per upload. The shell starts in the
shared folder. Use relative paths there. This implementation handles one
active ADB stream. Use one terminal or transfer at a time.
