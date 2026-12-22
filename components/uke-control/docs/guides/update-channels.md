# Package channels

## Update a Fedora Rawhide Dev image

Open a terminal and run each command on its own line. If an older Control
reports `Unsupported Fedora release` on KDE Plasma Mobile, update Control
first through the Dev repository included in the image.

```sh
sudo dnf upgrade --refresh uke-control
uke-control --version
sudo uke-control update --check
sudo uke-control update
```

Use version 3.98.1 or later. Review the DNF transaction, including required
firmware dependencies, before confirming. The preview can download packages.
It leaves the selected channel, installed RPMs and boot slots unchanged.
Review the plan before applying it.

The `-unstable` suffix in `uname -r` is a kernel identifier. A saved
`unstable` selection and a recognized signed Rawhide Unstable repository
resolve to Dev. Control uses the Dev signing key and updates the repository
configuration when you confirm the transaction.

If DNF cannot find the update, check the enabled repositories with
`dnf repo list` and the selected channel with `uke-control channel status`.
If the release is still rejected, include the output of the following
commands in the issue. Leave the Fedora release files and signature checks
intact.

```sh
grep -E '^(ID|VERSION_ID|VERSION|RELEASE_TYPE|REDHAT_BUGZILLA_PRODUCT_VERSION)=' /etc/os-release
dnf5 --cacheonly --dump-variables | grep '^releasever '
rpm -q uke-control
```

## Follow an update in the terminal

Uke Control 3.103.0 shows progress automatically for `sudo uke-control update`
and `sudo uke-control update --check`. A moving bar and elapsed time indicate
work with no known total. During downloads, `~` marks an estimate based on the
size of the staged archives and the DNF download bound. Transaction and
signature checks show completed items and the total for that step.

Review the packages grouped by action, their repositories, the archive size
and the change in RPM payload size. The payload estimate excludes temporary
files and boot staging. The prompt still defaults to cancellation. After
confirmation, DNF displays installation progress. Completion of a package
check alone does not indicate a successful installation or boot.

Use `--json` for automation. Redirecting either output stream or setting
`TERM=dumb` keeps the plain report without terminal progress. Set `NO_COLOR=1`
to use the interactive display without color.

## Repair Uke repositories without installing updates

Uke Control 3.99.0 can restore the selected repository even when a package
download is unavailable. First preview the channel and Fedora target.

```sh
sudo uke-control update repair --check
sudo uke-control update repair
```

The second command asks before writing changes. It checks the effective URL,
key location and signature settings. It keeps active package exclusions and
disables superseded Uke aliases. It leaves installed packages and boot slots
alone. Run `sudo uke-control update --check` afterwards to check the actual
download and update plan.

The normal update uses the same detection automatically. A single active
channel takes precedence. If no Uke repository is enabled, Control uses the
saved channel. The previous Unstable and uke-dev Rawhide addresses resolve
to Dev. With conflicting or unknown channels, run `uke-control channel status`
and explicitly select the channel you intend to use. For example, on Rawhide
you can select Dev with `sudo uke-control channel select dev`. A pending
package operation needs separate recovery before a repository repair.

| Fedora target on AArch64 | Available channels |
|---|---|
| 44 or 45 | Stable |
| Rawhide | Stable and Dev |

The updater uses Fedora release data and DNF across desktop editions.
Minimal Rawhide installations can supply the numeric version through the
installed Fedora release RPM. Conflicting identities stop the update.

## Recover an interrupted update

Starting with Uke Control 3.100.0, rerun the usual commands.

```sh
sudo uke-control update --check
sudo uke-control update
```

Control waits up to five seconds for another package manager. If a download
is interrupted, a mirror drops an RPM or cached metadata is missing, Control
tries the plan once more with an empty private cache. It discards partial
files from its own attempt and preserves the system cache. Review the new
package list before confirming. JSON plans report
`recovery_action: retried_with_private_cache` after a successful retry.

If RPM completion was recorded and no boot step remains, the second command
asks to finish the interrupted update. It can do this offline. It does not
reinstall packages or start another upgrade. Run the preview again to check
for newer packages.

| If the update stops | What to do |
|---|---|
| DNF is still busy | Let the other transaction finish and rerun the preview. Leave the lock file in place. |
| The fresh download also fails | Check connectivity and repository availability, then rerun the preview. |
| Storage is low | Check `df -h / /var` and `df -i / /var`. Keep recovery images and both boot slots intact. |
| The signature, key or checksum fails | Stop and check the repository and signing key. Keep verification enabled. |
| RPM completion is unknown | Inspect `sudo dnf5 history info last` and `uke-control channel status` before deciding how to recover. Control will not replay the transaction. |
| A boot step or channel change is pending | Inspect `sudo uke-control channel sync --dry-run` and `sudo uke-control update status` before continuing. Avoid rebooting until boot selection is verified. |

## Channel operations

On Fedora userdata A/B installations, kernel package cleanup runs after
boot acceptance and automatic staging. It preserves the packages for both
verified boot slots and waits while a new trial is pending. Cleanup removes
older Senemos mainline package pairs through DNF only if the transaction
contains exactly those pairs.

```sh
sudo uke-control update cleanup
sudo uke-control update cleanup --apply PLAN
```

4 November 2026, 2.8.1-11: `channel set`, `branch`/`brunch` and `update`
use conservative upgrades. They retain newer installed versions and installed
extras absent from the destination, listing each package and retention reason
in the plan. Retained packages cannot be replaced or removed indirectly by
dependency resolution. Kernel version locks remain effective; unchanged or
newer installed kernels require no updater call. An empty update with unchanged
repository policy completes without confirmation, RPM execution or journal/boot
writes. This supersedes earlier descriptions of set/update as exact version
synchronization.

Scriptlet pipe errors are handled as I/O failures rather than deferred SIGPIPE
termination. Completed receipts are flushed before user-cancellation signals
are restored, including results larger than the standard stream buffer.

`channel sync` remains the explicit exact-version operation: it can downgrade
project packages and refuses missing target replacements. It also resumes a
verified pending operation. Ordinary channel selection is not a userspace
rollback and does not erase installed applications to fit a destination.

4 November 2026: package operations report repository refresh, downloads,
RPM installation, scriptlets and guarded finalization on standard error.
Explicit JSON results remain on standard output. Multiple enabled aliases of
one normal COPR channel can supply an implicit selection; custom directories
and mixed channels cannot. An incomplete target reports all missing installed
components before any package or persistent channel change. It still requires
compatible target packages; missing components are never silently removed.

30 October 2026: a failed native transaction reports its RPM, signature and
transaction diagnostics while retaining the pending channel. Correct the
reported problem before running `channel sync`. Failure before RPM execution
may have no DNF history entry.

30 October 2026: Fedora 46 Rawhide reports `releasever=rawhide` to DNF.
The RPM dist check uses the numeric `VERSION_ID` from os-release in this case.
Numeric DNF and os-release versions must agree; an unresolved numeric version
still blocks the transaction.

29 October 2026: source routing selects Fedora 44, Fedora 45 or Rawhide from the
installed os-release data. Channel changes stay in that release's COPR chroot;
a distribution upgrade is a separate operation. Candidate RPM dist tags must
match DNF's installed Fedora release. Signatures, vendor restrictions, private
touch-data exclusions and exact kernel guards remain required. Native Fedora 44
x86_64 compilation is separate from AArch64 RPM and tablet acceptance.


21 October 2026 vendor correction: planned replacements use an exact package
NEVRA with its selected repository and vendor as per-job constraints. This
permits declared renames under `allow_vendor_change=False` without changing
that global setting or allowing unrelated vendor transitions. libdnf5 5.4.6
applies these exceptions through spec jobs; its explicit package-ID jobs ignore
the vendor setting. The resolved transaction must still contain each exact
replacement and may not remove packages or alter protected identities.

Reviewed implementation: DNF5 5.4.6.0, commit
`1b2de4bdc2f25a6de2884fb2cf81f80a8ce2a567`,
[`add_rpms_to_goal`, `add_install_to_goal` and `add_reinstall_to_goal`](https://github.com/rpm-software-management/dnf5/blob/1b2de4bdc2f25a6de2884fb2cf81f80a8ce2a567/libdnf5/base/goal.cpp).
Signed host fixtures run with global vendor changes disabled; downgrade,
same-NEVRA replacement, combined update/rename and original Fastfetch return
pass, while an unrelated foreign-vendor candidate remains unchanged. The old
package-ID path reproduces the vendor refusal. These fixtures do not activate
a tablet kernel or establish physical behavior.

21 October 2026 private-data correction: `uke-local-touch-data` is a retained
device-private package, outside public channel synchronization. Its absence from
COPR does not prevent sync/update. Public candidates with that exact name are
excluded; any indirect transaction that replaces or removes it is refused.
The exception does not cover other `uke-local-*` names or obsolete generic
firmware providers. Calibration is never uploaded or substituted from COPR.

29 October 2026: the exact `uke-video-firmware-local` package is also retained
outside public synchronization. Its locally extracted VPU firmware has no
reviewed redistribution license. Public candidates cannot replace or remove it;
other similarly named packages receive no exemption.

21 October 2026 correction: without a saved selection, status and implicit
operations use exactly one enabled normal Stable or Dev COPR. Missing, multiple or custom-only
repositories require an explicit selection. Unreadable, empty, malformed,
symlink or hardlinked channel records are refused. Status reads no package
metadata from the network; private pending state remains root-only.

18 October 2026. Native C++ implementation against libdnf5 5.4.6 or later,
initially scoped to Fedora Rawhide AArch64 on Uke. Host fixture results and
tablet acceptance are separate. The original Fedora repositories and unrelated
third-party repositories retain their configuration.

```sh
uke-control channel status
sudo uke-control channel set stable --dry-run
sudo uke-control channel set stable
sudo uke-control channel set dev
sudo uke-control channel sync
sudo uke-control update --check
sudo uke-control update
```

`branch` and `brunch` remain compatibility aliases for `channel`; use `channel set NAME` in new commands. Mutations show the
resolved transaction and ask for confirmation; `--yes` accepts that transaction.
`--dry-run`, also spelled `--check` for `update`, resolves without RPM, channel,
repository or boot changes. It may refresh metadata and requires root for the
system package lock. It returns zero for a successful preview, including one
containing updates; it is not DNF's check-upgrade exit-code interface.

| Selection | Enabled Uke COPR | Kernel preference |
|---|---|---|
| stable | mcc45tr/uke-linux | Latest non-prerelease Uke kernel in that repository |
| dev | mcc45tr/uke-linux-dev | Rawhide AArch64 only. Prefer a newer Uke release candidate when available. |

The requested Dev selection is retained when no RC exists. A later sync
or update checks again. An RC older than or equal to the newest final package
is superseded and does not prevent that fallback. RC versions must be valid RPM versions, for example
`7.4~rc7` in the `senemos-uke-linux-kernel-mainline` family, with matching
core/modules/DTB/boot packages. A new package-family name requires a reviewed
updater/selector extension. This command does not
download an arbitrary upstream kernel: the package must carry Uke integration
and pass the existing kernel updater. Prerelease versions are excluded from
ordinary DNF selection in Stable. Package selection and the running kernel
are reported separately; no automatic reboot occurs.

Exact synchronization (`channel sync`) covers installed packages also offered by the selected COPR,
packages with a recorded Uke COPR origin, and project package names `uke-*` and
`senemos-uke-*`. It does not install every optional package from a repository.
For this explicit operation, the native solver upgrades or downgrades packages to the selected exact
NEVRA. A matching version from another repository or a local RPM is reinstalled
from the selected repository, so matching version labels cannot hide a different
payload. An installed project package missing from the target blocks the whole
transition. Promote its matching package or resolve the obsolete component
explicitly; the tool does not silently delete it or its dependants.
Any replacement `uke-control` must provide `uke-control(channel-api) = 1`; otherwise
the transition is refused before changes. Promote a compatible manager into
the destination first. Downgrading to a manager without these commands would
remove the return path even if the RPM transaction itself succeeded.

20 October 2026: renamed child packages are accepted only through paired
Provides/Obsoletes in the selected signed repository. Different replacement
names are ambiguous and fail. The solver must replace the old package and
install the declared new package together; a virtual Provide alone is
insufficient. Kernel packages, including the old KVM namespace, remain retained.
The normal-kernel selector does not infer a normal kernel from an isolated KVM
core. Source families and child names are defined in
[`packaging/families`](../../../../packaging/families/README.md).

The withdrawn Fastfetch fork is a deliberate exception: the exact replacement
must come from Fedora's `rawhide` repository, including a necessary downgrade.
No other project package is handed to an arbitrary outside repository. If the
original replacement is unavailable, the whole transaction is refused.

`sync` explicitly reconciles target versions or resumes a pending operation.
Without a saved selection it requires one unambiguous normal channel, including
aliases of that same channel. Recovery retains the original selection/update/sync
mode recorded before interruption.
`update` upgrades selected-channel and distribution packages in one dependency
transaction while retaining newer installed versions and unavailable channel
extras. `channel set` applies that conservative channel policy without requesting
distribution-wide upgrades. Both honor version locks. Dependency failures,
duplicate repository definitions and unintended package removal are errors.
There is no `nodeps`, signature bypass,
skip-broken, skip-unavailable or automatic dependency-erasure fallback.

The active Uke COPR has priority 1 and package signature/TLS checks enabled.
Existing Uke aliases and custom COPR directories are disabled. Other repositories
continue to supply dependencies. Canonical missing definitions are added to
`/etc/yum.repos.d/uke-control-channels.repo`; selections and security settings
are stored in `/etc/dnf/repos.override.d/zz-uke-control.repo`. Both definitions
may remain visible in `dnf repo list --all`; only the selected Uke channel is
enabled for normal DNF use. Files are retained for recovery rather than deleted.
Manual changes made by a root administrator can override policy; `channel status`
shows the saved selection and configured repository enablement without network
access. Synchronization checks the persisted repository policy before running RPM.

New COPR key imports accept only these reviewed fingerprints:

- stable: `30DFB81A724CE0762F9DF77F844A293E5068FAFE`
- dev: `67F63EFD4602A9FC1D506C9F323C18871901F98C`

A changed key requires review and an updated application; it is not silently
trusted. The selected repository's canonical HTTPS metadata/key URLs are used.
Package signatures are checked before repository policy is changed.

Control 3.101.0 keeps installed kernel payloads, modules and deployment
companions in place. A merged kernel update matches the main package, core
and singleboot profile, plus the exact noarch deployment companion when the
core requires one. Only the old singleboot selector may be replaced by its
reviewed successor. The package manager checks both sides of that change in
the stored transaction. A new RPM identity cannot reuse an installed module
directory. Existing install-only selectors and version locks remain in force.

If a repository is missing part of the kernel set, the regular update keeps
the installed kernel and checks again on the next run. It also defers a new
kernel while an A/B trial is pending or the candidate matches a recorded boot
failure. Other eligible packages may still update. The plan explains the
decision in `kernel_update_notice`. Explicit synchronization still requires a
complete eligible set.

The kernel updater waits up to five seconds for a busy automatic update lock.
An implicit RPM trigger can skip a rejected default only after verifying the
approved running baseline. An explicit kernel transaction must match the
selected profile. If an update was interrupted after RPM completion and the
exact target has since booted successfully, run `sudo uke-control update`
again. Control checks the approved slot, boot image, default profile and
installed bundle before offering to finish the records without staging again.
The
`kernel_activation_pending` field remains true while the package-selected
kernel differs from the running kernel, including after staging. It does not
establish that the selected boot profile changed. Updater failure keeps the channel pending and
reports that the tablet must not reboot. Stock firmware, Android A, storage
layout, persist policy and the updater's battery/backup checks are not bypassed.

Downloads and signatures precede persistent channel changes. Root-private
`channel-pending`, versioned `channel-operation`, `channel-transaction.json` and
`channel-repositories.before` records under `/var/lib/uke-control` describe
interrupted work. The saved successful channel is committed only after the RPM
transaction and required boot selection succeed. If an operation is interrupted,
`channel sync` can replan only before RPM starts. Once RPM is durably complete,
it resumes the recorded original kernel's boot/selection finalization without
replaying RPM or resolving a new transaction. An unknown RPM outcome refuses
automatic retry and requires DNF history/boot-state inspection. Root channel
status reports operation IDs and phases; no userspace rollback is promised.
An interrupted `.new` file is refused for inspection. RPM/scriptlet failure can
leave some packages installed; read DNF history and the retained record. Do not
reboot an incomplete kernel transition.

Build admission uses the original native libdnf5 and librpm. No shell command,
DNF4/Python backend, donor installer or project Python payload is invoked.
`make check` covers parser/refusal contracts. `make check-repositories`, run as
root in a disposable host container with rpm-sign, GnuPG and createrepo_c,
exercises signed local repositories and an isolated RPM database. None of these
checks establishes a tablet channel switch, kernel boot or rollback result.

30 October 2026: preview includes download/RPM payload totals and filesystem
bytes/inodes. Staging peak remains unknown; native RPM space checks remain
required. No kernel cleanup occurs without complete running/selected/recovery,
module, firmware and boot reference ownership. The boot helper must be trusted
before mutation or supplied by the planned helper package. A common maintenance
reservation excludes prepared layout/resize. Catchable termination is deferred
during mutation; SIGKILL/power loss can still leave uncertain RPM completion.
