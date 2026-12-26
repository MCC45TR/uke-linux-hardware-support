# Uke firmware 3.0.304.0-34

Use the signed 3.0.304.0-33 source from Dev build 11578620.
Apply packaging.patch to the spec and apply each runtime patch inside
the matching extracted source directory. Archive the two directories
in sorted order with numeric owner and group zero and timestamp
2026-12-26 00:00 UTC. Exclude Cargo.lock and build outputs.

The managed firmware helper recognizes Senemos Dev and Stable kernel
releases alongside earlier releases. Keep exact source metadata, hardware
ownership checks, deferred firmware admission and the idle source list.
