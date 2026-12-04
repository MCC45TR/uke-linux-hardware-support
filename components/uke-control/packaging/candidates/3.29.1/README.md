# Uke Control Core 3.29.1 candidate

The [3.29.0 source build](https://copr.fedorainfracloud.org/coprs/build/11424743/)
is the parent. Run `bash assemble.sh PARENT_SRPM NEW_OUTPUT_DIRECTORY` to
replay the charge watcher help correction on that exact source package.
The script verifies the parent and patch digests before generating the
candidate SRPM. Run it on a Fedora build host with rpm-build, cpio and
Git installed.

The `ukectl` directory contains the candidate's Rust sources. The RPM spec
and accompanying inputs retain the original Fedora package integration.
Native package and fitted device validation remain separate.
