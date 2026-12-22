# Uke firmware 3.0.304.0-32

Use the signed source RPM from Dev build 11572924. Apply packaging.patch
to the recipe and idle-dev60.patch to the unpacked Source15 runtime.
Repack the runtime without Cargo.lock or build outputs.

Initial provisioning supports the 7.3.9-60 Dev kernel with its matching
source identity. The CDSP must be offline, the pogo driver must be unbound
and FastRPC must be inactive. Existing firmware verification still applies.
