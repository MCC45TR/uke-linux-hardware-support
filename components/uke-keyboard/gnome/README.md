# Uke Keyboard for GNOME

Install `uke-gnome-keyboard-rs` on Fedora with GNOME Shell 51 and log in to a GNOME Wayland session. In Extensions, enable **Uke Keyboard**. The extension runs only in the user session. GNOME retains control of the login and lock screens.

Open **Uke Keyboard** for preferences and an interactive preview. Tap a text field to open the docked keyboard when no hardware keyboard is attached. Use the app menu for a floating keyboard or the desktop layout with touchpad. The commands are `--dock`, `--float`, `--desktop`, `--hide`, `--settings`, `--preview` and `--version`. Disable the extension to return to GNOME's keyboard.

The GTK 4 panel uses libadwaita and GNOME's installed keyboard and emoji data. Turkish Q and F include dedicated Turkish letters. Spelling and swipe input use local Hunspell dictionaries. Dictation runs on device. Clipboard history is collected when the clipboard view is opened. Pins persist in the user's settings. Private mode disables these tools. The desktop layout can enter laptop mode on separate adjoining internal and external displays with an active local session and Uke motion data.

The Cargo project shares input modules with Uke Keyboard. Run `bash gnome/build-srpm.sh STAGING VENDOR_ARCHIVE MODEL_ARCHIVE` from the parent directory with the pinned 6.37.7 inputs. The source package contains only the dependency closure of the GNOME build. The RPM includes the extension, panel and dictation helper together.
