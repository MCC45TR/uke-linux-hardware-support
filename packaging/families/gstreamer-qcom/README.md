# GStreamer V4L2 Qualcomm DMA-BUF backport

The [Dev source workflow](../../dev/track/gstreamer-good-srpm) uses Fedora Rawhide's signed `gstreamer1-plugins-good` source RPM and preserves the Fedora package split. The first version with Iris QC10C encoder layout negotiation is `1.28.10-1.fc46.6.uke`. The spec in this directory retains the original 1.28.9 backport and supplies its patch list and format checks.

## Buffer formats

- Patch 1 replays Robert Mader's commits `08d0be8181fd8c7e4b833cce872287530443c220` and `f97b4a424fea11b02709c27249208c06a129e633`. They define QC08C as compressed NV12 and QC10C as compressed P030 and use the driver's allocation-plane count. [GStreamer merge request 8195](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/merge_requests/8195.patch)
- Patch 2 calculates both DRM planes from the coded size and uses `GstVideoMeta` and `GstVideoCropMeta` to carry the layout and visible rectangle. The decoder prefers compression when its peer advertises the matching modifier. [Linux layout specification patch](https://lore.kernel.org/r/20261106-ubwc-format-docs-v2-6-82949f88f030@oss.qualcomm.com)
- Patch 3 selects HEVC on the encoder's coded queue before querying raw input formats, so drivers can report the formats available for HEVC. [Stateful V4L2 encoder interface](https://www.kernel.org/doc/html/latest/userspace-api/media/v4l/dev-encoder.html#querying-capabilities)
- Patch 4 gives P030 importers the visible width when the crop starts at the left edge and the original pitch and plane offsets still describe the allocation. This lets the sampler clamp chroma at the visible edge.

The [Dev patches](../../dev/track) also preserve decoder DMA-BUF lifetime during handoff, negotiate encoder levels, and check Iris HLG support. An Iris encoder importing QC10C requires a single DMA-BUF with matching pitch, chroma offset and crop. The encoder can negotiate a larger coded height before it allocates its queues. A layout change on active queues requires renegotiation.

Since `1.28.10-1.fc46.7.uke`, Iris can retain explicit `bt2100-pq` or `bt2100-hlg` tags from parsed VP9 profile 2 streams when the capture queue leaves the color description unspecified. This applies to 10-bit 4:2:0 on P010 and QC10C. The decoder leaves untagged streams and existing driver color descriptions unchanged.

## Updates and return to Fedora

The existing PC watcher tracks signed Fedora inputs. Configure its archive directory with a single absolute path to `copr-rpms` in `${XDG_STATE_HOME:-$HOME/.local/state}/uke-dev-watch/gstreamer1-plugins-good.srpm-dir`. Keep the family files here or in `track/gstreamer-qcom` beside the installed watcher. The worker replays the verified upload. The PC prepares each new version independently from Fedora. An unexpected package split, archive conflict, source mismatch or failed build stops the update and reports a failure through the watcher service.

The RPM checks both compressed formats, the coded format query and Iris import negotiation. Verify allocation identity, linear fallback, decoded colour, crop, resolution changes, encoder output and Wayland presentation on the device. Once the Fedora provider passes the same checks, return the installed split packages together through a scoped DNF transaction allowing the Fedora Project vendor. Retire the Dev override and remove the two explicit names from the Uke repository allowlist after the transition.
