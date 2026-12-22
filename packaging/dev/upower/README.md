# UPower history for Uke Dev

This temporary delta applies to Fedora's UPower daemon. It keeps the five
Fedora text files, the public power API, battery policy, and save cadence.
The kernel cannot control how the daemon serializes history. Only complete
new rows are appended between compactions. The live history drops expired
samples on load and save. Physical cleanup is batched until the next save
after six hours of expired rows or more than one eighth of the live row
count. Custom windows compact on expiry.

The existing PC Rawhide timer runs the refresh script. It authenticates
the Fedora SRPM, prepares the distribution source including patches and
tests three saves against a large fixture. If stock passes, the timer stops
submitting this delta. The next higher Fedora release wins on a normal
update of both upower and upower-libs. No version lock or epoch is added.
Check the selected packages and history on the device before retiring the
Dev producer. For early rollback preview a DNF distribution sync of both
packages with only the signed Fedora repositories enabled.

The automatic build path accepts the reviewed file hash and spec layout.
Other changes and unsuccessful builds require review and generate a user
service failure and notification. The lock records the last good Fedora
EVR, revision and Dev build ID. The initial successful build seeds it.
The render script takes the upstream version, Fedora release, signed SRPM
SHA-256 and Uke revision. Run its output in a clean directory and run
the srpm script there. All checks run inside the UPower build.

USB and wireless supplies can be enumerated before their first online
reading succeeds. Classify the exported attributes at coldplug and keep
the ordinary live refresh for values. The build tests absent properties,
temporarily empty properties and the Wacom fallback. The source recipe
pins both changed files. If either changes, review the delta before
resuming builds. Check both supplies when moving back to Fedora.

For the Qualcomm battery, inspect UkeChargeMode on the system bus or run
`upower -i /org/freedesktop/UPower/devices/battery_qcom_battmgr_bat`.
The read-only charge-mode line uses the active kernel charge_type while
charging. Fast describes the reported battery charging phase. Only an
explicit Turbo value qualifies for the turbo label. Current standard
Linux charge types have no separate Turbo value. Neither a PD supply nor
a power rating establishes Turbo. This extension changes no charge limits.
On stock Fedora the Plasma applet tolerates a missing property.
