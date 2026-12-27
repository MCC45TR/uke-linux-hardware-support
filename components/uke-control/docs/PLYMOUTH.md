# Startup and update status

Uke Control reports startup, offline package installation and verified A/B
transitions to the Senemos Plymouth theme. The status hooks are optional.
They never launch a transaction, choose a slot, accept a kernel or request a
power transition. Firmware progress remains with the native Plymouth provider.
GDM owns its display handoff. Plasma Login uses the existing bounded Uke handoff.

## Desktop status

The display settings helper can read two root-owned single-line files.

* `/run/uke-splash/preparation` reports current offline preparation, if any.
* `/var/lib/uke-splash/result` reports the latest observed offline transaction.

A download does not imply an armed restart. DNF5 completion requires the
provider's finish message for the same systemd invocation. PackageKit must
replace its previous results. An interrupted transaction may have an unknown
outcome. A package success with a staging failure is reported separately.
Installed kernel acceptance remains in the existing boot health report.

The graphical session shows each new result once per user. The action opens
the startup screen settings in Uke Control. No package names, credentials,
personal paths or free-form error messages are included in the summary.

## Theme interface

`plymouth update --status=uke-event:NAME` carries a fixed event name.
The root-owned `/run/uke-splash/event` file carries the current phase across
a Plymouth restart. A/B events contain only a verified slot suffix. Native
Plymouth owns percentages and password prompts. No fastbootd target is
advertised on systems without separate support.

## Special restart requests

Only an explicitly authorized `uke-control restart-target recovery` or
`uke-control restart-target bootloader` request can use the desktop restart
route. Both require root and a verified Uke board. Recovery uses the installed
`uke-recoveryctl reboot recovery` command and its firmware and slot checks.
Bootloader mode requires the kernel's bound reboot-mode provider and honors
shutdown inhibitors. A missing provider never triggers an alternative reboot.

## Thermal shutdown

The power-off screen can show a thermal protection message only after an
explicit, recent kernel shutdown report for the current boot. An ordinary
temperature warning, throttling, a missing journal or a restart keeps the
normal screen. Emergency power loss may leave no time to display a message.
