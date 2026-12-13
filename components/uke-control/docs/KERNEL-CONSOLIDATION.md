# Kernel delivery in Control

18 November 2026. The running POCO Pad X1 uses the original
`systemd-growfs-root.service` to grow the mounted EXT4 filesystem. It
completed successfully in this boot. The old Uke growth service is masked.
The local capacity check separately compares the mounted filesystem and its
physical userdata partition before login. Keep that check and its ordering
when folding its implementation into the existing `ukectl` startup.
Control 33 prepares a drop-in that sends its diagnostics to the journal
during Plymouth. It adds no unit.

The live inventory had seven running Uke services. The temporary shutdown
tracer had three tasks and approximately 79 MiB attributed to its cgroup.
Approximately 78 MiB was file cache and 0.6 MiB was anonymous memory. Its
ordinary-runtime retirement needs preservation of the next shutdown capture
and a verified on-demand entry point. Standard systemd handles mount and
filesystem lifecycle where supported. Kernel and DT own hardware protocols
and lifecycle, while remaining required system policy uses the existing
Control entry points. [systemd-growfs](https://www.freedesktop.org/software/systemd/man/latest/systemd-makefs%40.service.html)

7 November 2026: the separate installation-profile package's file requirement
can prevent ordinary DNF upgrades when filelists are not loaded. A device dry
run reproduces the failure. Loading filelists resolves all six systemd upgrade
candidates. The original Fedora `systemd-udev` package still owns `systemd-growfs`.

The candidate retains exact source RPMs Control2.8.1-26/COPR11268045 and boot
integration1.8.102-1/COPR11272089. Control's terminal/client/diagnostic payloads
and the boot, installation-profile and kernel-update runtime become one Control
RPM. The existing optional client SDK remains a separate build dependency.
No previously uninstalled development recovery aliases are added to the runtime.
All source archives remain unchanged and all original build and check sections
run in COPR. No native compilation runs on the tablet.

Compatibility names and feature capabilities satisfy existing kernel and GUI
dependencies. Original helpers retain their paths, while `uke-control` remains
the public settings interface. DNF invokes the retained updater through one
transaction file trigger. Alternating A/B, complete module/boot admission,
rollback defaults and the selected local rollback preference remain unchanged.
The three persistent update configuration files retain `config(noreplace)`.

An explicit migration snapshot preserves enabled, disabled, masked, runtime and
active states of units that legacy package-removal scripts can disable. The
emitted lifecycle fragments are tested with isolated providers. No snapshot
contains calibration, keys, audio data or a partition backup. Kernel selection
and raw slot preservation require separate device admission.

The dependency now names the original Fedora provider `systemd-udev`, avoiding
the filelist bootstrap problem when replacing the old classifier package. A
vendor DNF configuration loads filelists for other retained file dependencies;
administrator configuration keeps its normal precedence. Protected-package,
signature and dependency checks remain enabled.

The candidate needs COPR compilation, actual RPM dependency/script/file review,
upgrade-solver checks and a DNF device transaction before runtime acceptance.
This source change does not establish new driver, encrypted-root, Secure Boot,
TEE key-service, speaker-protection or HDMI timing acceptance.

The first native candidate, COPR11283172, passed the retained runtime and new
lifecycle checks but failed final file packaging: absolute doc/license operands
were interpreted as BUILDROOT paths. The corrected composer stages every retained
boot document under a distinct relative name, including all license texts. The
source-worker fixture rejects absolute operands. No runtime binary was published
by the failed candidate; the corrected attempt retains version2.9.0-1.

COPR11283195 subsequently passes the complete native build and is installed
through DNF. The kernel7331 transaction still refuses before either raw boot
slot changes: both the updater and the private-color helper only parse731.
The Control2.9.0-2 source retains the exact color0.7.0-1/COPR11261358 source RPM
(SHA2565640dbe8a1c3eff89762250c89c81a5f06c5700aff6fa4ae74c234ad2f98d1f1),
all its native checks, licenses and local-only preset admission. It transfers
the nonresident command into Control, with compatibility Provides/Obsoletes.
Factory tables and private calibration remain outside the public payload.

A shared strict parser admits canonical three-part versions from731 onward
and positive bounded revisions with the exact unstable suffix. Existing
same-running-kernel, signed source contract, exact panel, private permissions,
publication and failure-before-staging checks remain. Actual updater and color
fixtures add7331,73334,7402 and8001, including mismatch and running-candidate
refusals. Two native compilers also exercise52 parser cases. Compilation and
device staging remain separate admission gates.

The user explicitly requests a mandatory TUI package. Control2.9.0-2 therefore
requires the exact matching uke-control-tui RPM, rather than merely providing
the terminal binary from the main package. The client SDK remains optional.
The main runtime still owns the installation classifier, updater, client,
diagnostics and private-color provisioning, reducing independent producers
without moving desktop policy or private tables into the kernel.

The required device-local firmware helper also rejects7331. Its0.2-9 source
retains the exact0.2-8/COPR11263798 archive and acquisition/publication controls,
uses the same strict parser, and orders inactive targets by the whole upstream
version and revision. The original exact-source idle-current allowlist stays
unchanged. New synthetic publication tests cover newer versions restarting at1
without touching active consumers. This updates an existing required runtime;
it adds no new producer or resident service. Consolidation into its final
runtime owner still needs separate dependency and license admission.

Control292 first attempt11283433 passes the actual73-case updater guard in both
compilers, then stops when an existing isolated firmware mutant omits the newly
included release header. Its copy list gains that header, retaining every
original mutant and assertion. No binary RPM is published; the corrected
attempt retains2.9.0-2. The source worker compiles the isolated retained consumer
before starting the full native build to catch this missing-input class early.

Corrected292/11283490 passes834s and installs through DNF together with the real
TUI and firmware09. The original291 postun contains an empty shell subshell
after a retained systemd macro expands to whitespace. DNF reports that old
removal-script error even though all new packages install and the automatic
updater writes, syncs, reads back and selects inactiveB7331. Independent signed
package/header, complete derived boot image, unchanged currentA, module,
firmware and preference checks pass. The transaction error remains recorded.

Release293 prefixes every composed lifecycle subshell with the shell no-op and
syntax-checks all complete expanded scriptlets. This preserves empty original
hooks without introducing a new action. Source validation does not establish
the following native build or target update; upgrading the already installed
malformed292 may report its old postun once more. Do not modify the RPM database
or mask DNF errors to conceal that historical script.


8 November2026: Control2.10 folds the existing event-driven speaker session
bridge into the main RPM. Original executable/autostart paths and preferences
remain, with versioned compatibility for the retired orientation package.
Control/TUI2.10 installs through normal DNF with both boot images unchanged.
The old audio producer is removed after signed-package, ownership and rollback
solver checks. Its required source and signed recovery RPMs remain retained.

The original boot102 and color07 SRPMs are also present in the existing public
consolidation source archive. Their complete bytes independently match SHA256
06208c79c6271e8c8542d0693b47d9285007cbfd184e2504e2d48b79abb72a1f and
5640dbe8a1c3eff89762250c89c81a5f06c5700aff6fa4ae74c234ad2f98d1f1.
The retained293 source-worker entry uses those archive URLs. Current2.10
production uses the complete admitted293 SRPM and does not download their
standalone producers. Producer retirement still requires current job, repository
provider, source dependency and recovery checks; archive presence is not device
acceptance or authorization to remove runtime source components.
