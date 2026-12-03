# One-shot zram recompression

`uke-zram-recompress status zram0` reports the primary compressor, configured
secondary priorities and current zram statistics. The `huge` profile tries a
configured secondary compressor on pages the primary compressor could not
compress. A plan checks the active swap device, scan size and memory headroom.

```sh
uke-zram-recompress status zram0
uke-zram-recompress plan zram0 1 128
sudo uke-zram-recompress run zram0 1 128
```

To include costly pages that the primary compressor could already compress,
add `--min-size BYTES`. The kernel considers stored objects at least that
large and keeps the result if it fits below the threshold in a smaller
allocator class. This uses the same compressor and memory-headroom checks
as the huge-page profile. The candidate budget covers all occupied slots
because the kernel may queue them before applying the filter. Choose a
positive threshold smaller than a kernel page and below the allocator's
huge-object limit. The kernel checks its actual limit on submission and may
mark attempts that exhaust the available compressors as incompressible.

```sh
uke-zram-recompress plan zram0 1 128 --min-size 2048
sudo uke-zram-recompress run zram0 1 128 --min-size 2048
```

Use a priority shown under `secondary`. If that list is empty, a secondary
compressor must be configured before zram initializes. Fedora's
`zram-generator.conf(5)` accepts the compressors in priority order. For
example, `compression-algorithm = lzo-rle zstd` adds Zstandard at priority 1
when the existing primary is `lzo-rle`. Retain the actual primary, its
parameters and any other existing compressors and swap settings. The generator
applies this choice at the next normal boot.

A run makes a single kernel request on the reviewed Uke Linux 7.3.7 ARM64 ABI.
It allows 1–1024 compression attempts, with 128 by default. The kernel still
scans all device slots before compressing, so the profile also checks the scan
size, candidate count and available memory. The profile is intended for a
manual comparison. The before and after counters are instantaneous because
applications can continue to use zram during the measurement.
