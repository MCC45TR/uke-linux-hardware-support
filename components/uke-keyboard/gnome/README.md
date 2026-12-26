# Uke Keyboard for GNOME

Install `uke-gnome-keyboard-rs` on Fedora with GNOME Shell 51 and log in to a GNOME Wayland session. In Extensions, enable **Uke Keyboard**. The extension runs only in the user session. GNOME retains control of the login and lock screens.

Open **Uke Keyboard** for preferences and an interactive preview. Tap a text field to open the docked keyboard when no hardware keyboard is attached. Use the app menu for a floating keyboard or the desktop layout with touchpad. The commands are `--dock`, `--float`, `--desktop`, `--hide`, `--settings`, `--preview` and `--version`. Disable the extension to return to GNOME's keyboard.

The GTK 4 panel uses libadwaita and GNOME's installed keyboard and emoji data. Turkish Q and F include dedicated Turkish letters. Spelling and swipe input use local Hunspell dictionaries. Dictation runs on device. Open the clipboard to read the current selection. Optional history collects text and PNG images while the panel is visible. It holds up to 50 texts and three images in memory. Pin a text to keep it across sessions. Tap an image to enlarge it and choose **Paste image** to replace the clipboard and paste. Private mode disables these tools. The desktop layout can enter laptop mode on separate adjoining internal and external displays with an active local session and Uke motion data.

In desktop mode, tap **Fn** to switch the function row to media and system actions. Change those twelve actions and the six touchpad side buttons in **Button assignments**. Drag the move handle to position a floating keyboard or the size handle to resize it. The player title and seek bar use MPRIS when available.

The Cargo project shares input modules with Uke Keyboard. Run `bash gnome/build-srpm.sh STAGING VENDOR_ARCHIVE MODEL_ARCHIVE` from the parent directory with the pinned 6.37.7 inputs. The source package contains only the dependency closure of the GNOME build. The RPM includes the extension, panel and dictation helper together.
