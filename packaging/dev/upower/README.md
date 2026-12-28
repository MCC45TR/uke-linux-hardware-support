# UPower history for Uke Dev

This temporary delta applies to Fedora's UPower daemon. It keeps the five
Fedora text files, the public power API, battery policy, and save cadence.
The kernel cannot control how the daemon serializes history. Only complete
new rows are appended between compactions. The live history drops expired
samples on load and save. Physical cleanup is batched until the next save
after six hours of expired rows or more than one eighth of the live row
count. Custom windows compact on expiry.

The daemon reads one line at a time into compact sample arrays. A failed
read preserves the file for a retry at the next scheduled save. One warning
per file reports the number of malformed rows without logging their text.
A torn tail is discarded when the file is rewritten.

A recent graph normally reads the matching rows directly. When the clock
moves backwards, a separate index preserves the graph order. Charge and
discharge profiles ignore invalid readings and intervals with no elapsed
time. The underlying history remains available. The build checks all five
files against the Fedora library format, read recovery, timing changes,
the low battery threshold and ownership of results after expiry. Review
the history types and file format on upstream changes.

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

For automatic submissions put the absolute path to the existing private
SRPM archive in the single-line file
`${XDG_STATE_HOME:-$HOME/.local/state}/uke-dev-watch/upower.srpm-dir`.
The watcher checks the archived source package and uploads that copy.
It refuses to replace a different file with the same release name.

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

Each Qualcomm battery refresh reuses a valid live voltage if the device
lacks a design voltage. On charge-based packs the same signed current
reading supplies the direction check and the rate. Zero or unavailable
readings retain the normal retry. No sample persists into the next refresh.
The build exercises changing readings, full and absent packs, energy units,
other battery names, and invalid values. Check meter behavior alongside
history and supply detection when returning to Fedora.

For a Qualcomm battery change, UPower uses the cycle count and full and
design capacities carried by that event. All three readings must be
present and valid for the same charge-based pack. Polls, synthetic events
and incomplete messages use sysfs. Presence, status, temperature, voltage,
current and charge limits continue to use live readings. No event data
is kept for the next refresh.

A validated change can confirm the published battery model and technology.
The model must match exactly and the technology must be known and match
the reported chemistry. UPower still checks the vendor and serial directly.
A missing or different identity, a new battery or an ordinary poll uses
the original sysfs readings for both fields. The kernel cannot perform this
comparison against the device already published on D-Bus. Retire the
optimization when returning to the Fedora provider.
