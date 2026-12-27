# Uke Keyboard

Uke Keyboard provides the Rust and Qt input panel for Plasma Wayland. The Fedora package is `uke-plasma-keyboard-rs`. This directory contains the sources for the desktop, floating and static modes.

Run `bash packaging/build-srpm.sh /path/to/output` from this directory to prepare a source RPM. The script uses the locked Cargo dependencies and prepares the dictation inputs. See [Wayland protocol sources and licenses](protocols/README.md) and the [RPM recipe](packaging/uke-plasma-keyboard-rs.spec).

## Keyboard settings

Open **Uke Keyboard Settings** from the application launcher, use the settings button on the keyboard or run `uke-keyboard-settings`. The settings window works even when the input panel is closed. Changes use the existing Uke Control preferences and take effect on the running keyboard. Brightness and refresh rate require an active static keyboard.

The settings application ships in the keyboard RPM. To run it from a checkout with the Qt 6 development tools and Kirigami installed, use `bash packaging/build-settings.sh target/settings "$PWD/qml"` and launch `target/settings/uke-keyboard-settings`.

## Touch suggestions

Enable **Show Hunspell suggestions on the touch keyboard** in the keyboard settings or Uke Control. Tap a suggestion to accept it and advance to the next word. The row adapts to the keyboard width. Turkish and English include starter phrases and next-word suggestions. Spelling uses the installed Hunspell dictionary for the selected layout.

Predictions run locally and use a short excerpt from the current paragraph. The keyboard saves no message history for prediction. Private fields, the lock screen and terminals exclude the suggestion row.
