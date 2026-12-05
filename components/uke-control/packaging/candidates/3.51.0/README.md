# Uke Control Core 3.51.0 source

This is the source for the signed Fedora Rawhide AArch64 package. [COPR 11438826](https://copr.fedorainfracloud.org/coprs/build/11438826/)

Use `ukectl io-budget archive --limits 8 4 2048 1024 -- DIRECTORY NEW-TAR` to
create an uncompressed tar archive with the background storage budget. The
source and destination can be on different disks. The destination must be a
new filename on a filesystem that supports unnamed temporary files. The archive
appears at the destination when the transfer finishes.

Source239 contains the Rust CLI changes and contract tests. The signed recipe
and the complete checksum manifest identify the inputs from Core 3.50.0.
