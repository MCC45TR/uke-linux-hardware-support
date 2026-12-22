# Uke Keyboard

Uke Keyboard provides the Rust and Qt input panel for Plasma Wayland. The Fedora package is `uke-plasma-keyboard-rs`. This directory contains the sources for the desktop, floating and static modes.

Run `bash packaging/build-srpm.sh /path/to/output` from this directory to prepare a source RPM. The script uses the locked Cargo dependencies and prepares the dictation inputs. See [Wayland protocol sources and licenses](protocols/README.md) and the [RPM recipe](packaging/uke-plasma-keyboard-rs.spec).

## System Settings scrolling

The KWin input plugin requests a brief scheduling hint for the active System Settings window during single-finger vertical drags. The hint expires after 180 ms of stationary contact. After lift, it follows repaints for up to 310 ms and ends after a 60 ms gap. It lowers the minimum unless the drag had repeated repaint delays. It preserves existing nonzero utilization floors and leaves the system power profile unchanged.

## Touch suggestions

Enable **Show Hunspell suggestions on the touch keyboard** in the keyboard settings or Uke Control. Tap a suggestion to accept it and advance to the next word. The row adapts to the keyboard width. Turkish and English include starter phrases and next-word suggestions. Spelling uses the installed Hunspell dictionary for the selected layout.

Predictions run locally and use a short excerpt from the current paragraph. The keyboard saves no message history for prediction. Private fields, the lock screen and terminals exclude the suggestion row.
