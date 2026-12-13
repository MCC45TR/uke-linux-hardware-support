# Uke Plasma Keyboard Custom

This component retains the C++ and QML keyboard based on Plasma Keyboard 6.8.3. The current Rust keyboard lives in [uke-keyboard](../uke-keyboard/). The two components have separate RPM recipes.

See the [upstream source](README.upstream.md), [custom tools](README.custom-tools.md) and [patch series](docs/upstream-maintenance.md). Run `bash tests/source.sh` here to check the source manifest and packaging. Run `make -f .copr/Makefile srpm outdir=/path/to/output` from this directory to prepare the source package.
