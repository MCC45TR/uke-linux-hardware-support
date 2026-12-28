# Check published Dev build dependencies

Run this offline check on the Fedora development PC when DNF5 reports skipped
OpenPGP checks for `copr_base`. It covers the Fedora Rawhide AArch64 builder
in `mcc45tr/uke-linux-dev`. Run the commands from the repository root.

```sh
packaging/dev/test-build-inputs
packaging/dev/verify-build-inputs builds.tsv logs SHA256SUMS packages /path/to/dev-rpmdb
```

Prepare the following inputs in a private directory. Keep them unchanged
until the command exits.

1. List the expected successful builds in `builds.tsv`, one per line, without
   a heading. Use three tab-separated fields from the COPR API, in order.
   Supply the numeric build ID, `source_package.name` and
   `source_package.version`. Keep the epoch when present.
2. Save each complete `builder-live.log.gz` as `logs/<build-id>.gz`.
3. Use the matching verified Dev repository snapshot to prepare
   `SHA256SUMS`. For each published dependency, supply the lowercase SHA-256
   from primary metadata, two spaces and the RPM basename. Include one entry
   per file. Keep the expected digests independent of the downloaded files.
4. Place the corresponding signed RPM files in `packages/`.
5. Use an isolated RPM database containing only the Dev certificate. Check
   its fingerprint against the trusted project key before use. The expected
   fingerprint is `67f63efd4602a9fc1d506c9f323c18871901f98c`.

The parser checks the project, chroot, source package, transaction totals
and warning counts in the current DNF5 log format. It recognizes the Fedora
46 distribution tag. For each distinct Dev dependency the verifier checks
the file digest, both OpenPGP signatures, payload digest and the complete
package identity including architecture and epoch. See
[rpmkeys(8)](https://rpm.org/docs/latest/man/rpmkeys.8) and
[rpm(8)](https://rpm.org/docs/latest/man/rpm.8).

Use the results only on a zero exit status. Investigate missing inputs or
format changes before repeating the check. The logs are unsigned. This check
identifies matching published artifacts. It cannot establish which bytes
the temporary build environment consumed. Fedora dependency rows contribute
to transaction counts only. No builds, installations or schedules are created.
