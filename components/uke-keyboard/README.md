# Uke Keyboard

Uke Keyboard provides the Rust and Qt input panel for Plasma Wayland. The Fedora package is `uke-plasma-keyboard-rs`. This directory contains the sources for the desktop, floating and static modes.

Run `bash packaging/build-srpm.sh /path/to/output` from this directory to prepare a source RPM. The script uses the locked Cargo dependencies and prepares the dictation inputs. See [Wayland protocol sources and licenses](protocols/README.md) and the [RPM recipe](packaging/uke-plasma-keyboard-rs.spec).
