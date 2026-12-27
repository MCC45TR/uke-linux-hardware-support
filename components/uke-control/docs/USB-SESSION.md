# USB connections on Uke Linux

Use a data cable with the tablet in device mode. Unlock the tablet, then
open the USB settings in Uke Control or the USB selector in the Plasma
widget. If another service owns the port, stop its sharing session first.
The existing USB protection and charge-only policy take priority.

## Profiles

| Selection | What the computer gets |
| --- | --- |
| `charge` | Stops the current Uke USB session |
| `mtp` | Visible home files and folders or one selected folder |
| `ptp` | Read-only photo and video selection in that folder |
| `adb` | USB debugging with a computer key and an isolated shell |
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
this connection. By default the established session continues when the screen locks again.
Use `ukectl usb lock pause` to pause on lock, or `ukectl usb lock continue`
to keep transfers and enabled ADB access active. This setting can also be
changed from Uke Control and the Plasma widget.

Unplugging, changing sessions,
restarting the service or changing the shared folder or image ends the
grant. Leave SELinux enforcing. The service requires a kernel that
supports the configfs single_connection and session_access attributes.

Check `ukectl usb mode` for `"adb_isolated":true` after updating
Control and restarting the USB service. Older versions run ADB with your
login account's privileges. Stop sharing before upgrading.

An isolated ADB shell uses a dedicated service account. It cannot access
your home directory, desktop bus, display, or the tablet's network services.
Even in **MTP + ADB**, the computer needs separate approval for access
through MTP. If isolation cannot be established, there is no fallback
to your login shell.

Compare the displayed SHA-256 fingerprint with the
computer's key before choosing **Trust** in the KDE dialog. On the computer,
for the default key, use

```sh
cut -d' ' -f1 ~/.android/adbkey.pub | base64 -d | sha256sum
```

Choose **Deny** for unfamiliar keys. Manage remembered computers in Uke
Control. A remembered key
does not select an automatic profile. ADB does not listen on a network
address. A restart request from the computer requires approval on the tablet.

## Automatic connections

Select a profile in **Start after connecting and unlocking** or run
`ukectl usb auto mtp`. Plugging in while unlocked requests that profile
immediately. If the screen is locked, the request waits for the first unlock
on this connection. File sharing still needs its first password. The desktop
listener starts at sign-in. Choose `ukectl usb auto charge` to turn automatic
connections off. Existing saved defaults remain manual. A profile including
ADB also allows remembered computers to reconnect after the first unlock.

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

With sharing stopped, use `ukectl usb share '~'` to share visible home files
over MTP. Keep the quotes to prevent shell expansion. Dotfiles, links,
nested mounts and files owned by another user are excluded. To share one
folder instead, use `ukectl usb share Pictures` to select the
existing ~/Pictures directory or `ukectl usb image demo.iso` to select
~/demo.iso. Names use letters, digits, underscores or hyphens with up to
32 characters before the ISO extension. To forget the remembered computers
and stop sharing, use `ukectl usb trusted revoke all`.

## Commands on the computer

```sh
adb devices
adb shell uname -r
adb push example.txt /sdcard/example.txt
adb pull /sdcard/example.txt received.txt
```

The ADB shell starts in `/sdcard`. Each computer key has a separate
persistent directory for each tablet account. The old `~/USB` folder and
MTP files stay where they are. Revoking trust stops access and keeps
the data. Trusting the same key again restores access. Use one file at
a time with a new name, up to 1 GiB per upload through `adb push`.

The shell has a temporary home and limited system information. Desktop
screen capture, recording, system logs and desktop service queries are
unavailable. Port forwarding uses a private loopback network. The desktop
and its network connections are outside that network.

Run `adb shell` for an interactive terminal. With a shell_v2 client the
terminal follows window size changes and passes through ANSI colors.
Run `fastfetch` inside that shell and type `exit` to close it.

## Device identity and speed

The USB product name is **POCO Pad X1 Linux** or **Xiaomi Pad 7 Linux**
when the kernel identifies the model. Unknown hardware uses **Uke Linux**.
USB settings and `ukectl usb diagnose` report the negotiated link speed.
Actual file transfer speed also depends on the cable, host port, any
intermediate hub and storage performance.
