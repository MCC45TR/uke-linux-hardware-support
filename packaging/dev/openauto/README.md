# OpenAuto for Uke

The Dev package runs in the desktop session. It starts no system service.
It uses Fedora Qt 6. If Bluetooth pairing is requested, use the desktop
agent to confirm the phone. The receiver does not make the adapter discoverable.
Run `ukectl projection android-auto` or use the Wireless display section in
Uke Control. The standalone program is `autoapp`.

The account needs an authorized head unit certificate in
`~/.config/openauto/headunit.crt`, its PEM key in `headunit.key` and the
phone trust anchor in `phone-ca.crt` in the same directory. Set directory
mode 0700 and file modes 0600. Run `autoapp --check-identity` as that user
to validate file ownership, dates and key correspondence offline. The
check cannot establish issuer authorization or phone compatibility.
Do not use shared demo credentials. The RPM contains no credentials.

Connect a compatible phone with a data cable while the tablet is the USB
host. Use the phone's file transfer interface to start accessory mode.
The active seat needs access to the phone through Fedora's existing
media transfer rules. The package grants seat access to re-enumerated
Android Open Accessory interfaces. Running the app as root is unsupported.
The upstream network option requires a compatible phone head unit server.
Automatic wireless pairing and vehicle integration are unqualified.

## Source and retirement

OpenAuto comes from f1xpl/openauto at aa90412bf93b5a5078495ea85ac9270c6297d369.
AASDK comes from f1xpl/aasdk at 046b3b381595509d0939fa84b14a90978f46ff63.
Both projects are GPL-3.0-or-later. The packaging script removes the
example identity before creating source archives. Run `bash prepare INPUT
STAGE` with the two pinned GitHub source archives and the GPLv3 text as
`COPYING`. The build has no network dependency.

The existing Dev watcher checks both upstream branches and reports
changed revisions for review. When Fedora provides a compatible build,
verify the local identity checks, access rules, video and sound, then
mark the watcher entry as stock, switch via DNF and retire this producer.
