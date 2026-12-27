# VA driver checks on the development PC

Run the three fixtures against a trusted, GPU-enabled libva driver built for the
test process. They load the supplied library, initialize its public VA driver
table and use memory-backed V4L2 and DRM descriptors. They do not open a video
device or contact a live user bus. Use libva and libdrm headers, a C++17
compiler and a Linux PC with memfd support. Use the same headers as the driver.

```sh
tests/va-driver/check.sh /absolute/path/to/v4l2_drv_video.so current 480
```

Use `legacy` with the previous Core Meta 1.11.2 library. All three fixtures also
build individually for a target Linux sysroot. Pass a verified driver of
the matching architecture, the expectation and the picture count to each
executable. Keep assertions and dynamic symbol export enabled. An ARM64
user-mode emulator can execute the three programs on a PC. Set the emulator
library search path to the matching ARM64 libraries.

The encode fixture checks the mapping identity, luma and chroma markers,
queue drain, forced CPU mode, bounded coded results, overflow and failure.
An error diagnostic for each deliberately rejected completion is expected.
The decode fixture uses normal, remapped and still-mapped VP9 slices, including
invisible references. It compares submitted bytes and direct destination
identities. Its allocation counters depend on the pinned C++ vector behavior
and count only the three instrumented sizes during render and submit.

The surface fixture checks usage hints, explicit linear modifiers and the
fallback for unsupported cache modes. It rejects allocation, permission and
descriptor failures without retrying with different cache attributes. It
also exercises `vaPutImage` followed by two PRIME exports. An outstanding
map must block migration. A failed migration must preserve the derived
image and both planes. The first successful export must remain valid after
both VA objects are destroyed.

Use `ordered` with Core Meta 1.14.0 and later to include the fourth fixture.
It submits AVC Constrained Baseline, Main and High, plus HEVC Main and
Main10 at 2160 and 2176 coded lines for HEVC. Both exported and reimported
PRIME surfaces must receive the completion marker on the same backing
object. This checks display-delay controls and buffer reuse. The slice
markers are synthetic. Use an actual stream with reordered pictures to
validate output order on the device.

Use `packets` with Core Meta 1.15.0 or later. This includes `ordered` and
checks the encoded segment through a second mapping of the simulated
CAPTURE storage for NV12 and P010. The fixture changes a byte through the
exported descriptor and checks the mapped VA segment before unmapping it.
The driver must close every exported descriptor when the last user exits.

The synthetic events and payloads cannot measure codec throughput, decoded
image quality, physical cache coherency, power or display presentation.
