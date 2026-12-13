# GStreamer V4L2 Qualcomm DMA-BUF backport

This recipe uses Fedora Rawhide's `gstreamer1-plugins-good` 1.28.9 recipe and preserves its package names and split. The RPM revision sorts above Fedora's `1.fc46` build and below Fedora's next release increment. When the Fedora provider passes the same playback checks, move the installed split packages back together through DNF with a package-scoped transaction allowing the Fedora Project vendor. Remove the two explicit names from the Uke repository allowlist after that transition.

Use [the upstream 1.28.9 tarball](https://gstreamer.freedesktop.org/src/gst-plugins-good/gst-plugins-good-1.28.9.tar.xz). Its SHA-512 in [Fedora's source manifest](https://src.fedoraproject.org/rpms/gstreamer1-plugins-good/raw/rawhide/f/sources) is `b15a759fd03d526d17fcfee3ae3f4fa487b7d1cee21745bd280cb8f7307e8335c39d473740f002d2542481d2db05c181fa1658c4b7cee34ad715ef4f7f02383e`.

- Patch 1 replays Robert Mader's commits `08d0be8181fd8c7e4b833cce872287530443c220` and `f97b4a424fea11b02709c27249208c06a129e633`. They define QC08C as compressed NV12 and QC10C as compressed P030 and use the driver's allocation-plane count. [GStreamer merge request 8195](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/merge_requests/8195.patch)
- Patch 2 calculates both DRM planes from the coded size and uses `GstVideoMeta` and `GstVideoCropMeta` to carry the layout and visible rectangle. The decoder prefers compression when its peer advertises the matching modifier. [Linux layout specification patch](https://lore.kernel.org/r/20261106-ubwc-format-docs-v2-6-82949f88f030@oss.qualcomm.com)
- Patch 3 selects HEVC on the encoder's coded queue before querying raw input formats, so drivers can report the formats available for HEVC. [Stateful V4L2 encoder interface](https://www.kernel.org/doc/html/latest/userspace-api/media/v4l/dev-encoder.html#querying-capabilities)

- Patch 4 gives P030 importers the visible width when the crop starts at the left edge and the original pitch and plane offsets still describe the allocation. This lets the sampler clamp chroma at the visible edge.

The RPM runs a layout fixture against both formats on the build host. Tablet acceptance requires the actual decoded allocation, linear fallback, decoded colour and crop, resolution changes, and windowed and fullscreen Wayland presentation. Check the negotiated modifier and original allocation identity before attributing a performance result to this backport.
