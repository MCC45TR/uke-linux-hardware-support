# Uke Keyboard

Uke Keyboard provides the Rust and Qt input panel for Plasma Wayland. The Fedora package is `uke-plasma-keyboard-rs`. This directory contains the sources for the desktop, floating and static modes.

Run `bash packaging/build-srpm.sh /path/to/output` from this directory to prepare a source RPM. The script uses the locked Cargo dependencies and prepares the dictation inputs. See [Wayland protocol sources and licenses](protocols/README.md) and the [RPM recipe](packaging/uke-plasma-keyboard-rs.spec).

## Keyboard settings

Tap the gear on the floating, PC or static keyboard to open **Uke Keyboard Settings**. On the docked keyboard, hold **Hide** and tap the gear. The menu button beside the floating keyboard gear opens quick options.

You can also open the same window from the application launcher or run `uke-keyboard-settings`. The settings window works even when the input panel is closed. Changes use the existing Uke Control preferences and take effect on the running keyboard. Brightness and refresh rate require an active static keyboard.

The settings application ships in the keyboard RPM. To run it from a checkout with the Qt 6 development tools and Kirigami installed, use `bash packaging/build-settings.sh target/settings "$PWD/qml"` and launch `target/settings/uke-keyboard-settings`.

## Floating keyboard

Hold **Hide** and choose **Float**, or run `uke-plasma-keyboard-rs --float`. Drag the top handle to move the keyboard. Tap **Resize keyboard** and drag any edge or corner. **Done** saves the size and position. **Cancel** restores both. The compact and PC keyboards remember their placements separately.

## Rendering and memory

The panel loads the clipboard, language picker, gamepad controls, physical keyboard suggestions, touchpad and extra keyboard windows on demand. The login screen and PCs without the Uke dedicated display use Qt Quick software rendering by default. The Uke tablet desktop keeps OpenGL available for the dedicated display, including displays connected after startup. Explicit Qt Quick backend settings take precedence.

The dock allocates full-size drawing buffers on first use. After two seconds hidden it returns to a minimal surface while keeping the key layout and input connection ready. A quick reopen reuses the existing buffers. After another 30 seconds idle, the dock unloads the keys while keeping the input connection and locale. Focusing an eligible editor prepares the layout again. The mode menu preloads the floating component without opening a window. Private fields and the lock screen skip speculative loading.

The floating keyboard moves its existing Wayland surface while a separate input strip keeps the drag origin fixed. Only resizing from the top or left uses a temporary image. Steady taps inside floating letter keys send the character on release. Short, interrupted or ambiguous touches keep the contact recovery delay. Glide trails update in short segments as the finger moves. Docked and floating transitions estimate the next presentation time from the display rate and recent Qt frames. Tracking stops when the transition ends.

## Dynamic key boundaries

In **Typing**, enable **Dynamic key boundaries** to adjust the shared edges of printable keys. Short, steady taps teach independent horizontal and vertical offsets for each half of the keyboard, smaller regions and individual key positions. Consistent local taps receive more weight. A boundary moves by at most 8% of the smaller key dimension, capped at four logical pixels. Key labels and visual positions stay fixed.

At a shared edge, a Bayesian estimate combines touch location with local tap counts. When touch suggestions are enabled, the next letters of current completions can also influence a close call. Turning off dynamic boundaries disables this correction.

On POCO Pad X1, **Adapt to my grip using the SAR sensor** can select between two personal profiles when the physical SAR signal repeatedly settles in two distinct ranges. Only a steady tap can request a reading. Busy, missing, ambiguous or stale readings leave the keyboard using touch alone. The sensor never assigns a hand or chooses a letter.

Both options default to enabled on the tablet. The keyboard keeps aggregate offsets for up to three recent layouts per keyboard surface in memory. It saves no text or sensor readings. Turning off dynamic boundaries clears the profile. Private typing and the lock screen disable learning and sensor requests.

## Touch gestures

- Slide one finger across letters to type a word. A continuous crossing starts a glide. Overlapping thumbs keep typing individual keys. The recognizer follows rounded turns and uneven motion, and keeps sharp changes of direction in long strokes.
- For a doubled letter, draw a small circle inside its key without lifting your finger. For example, glide from E to L, circle L once and continue to İ for *elli*. Either direction works. You can still glide through a repeated key once and choose a word from the alternatives.
- Hold **Space** for 300 ms and slide horizontally to move the cursor. Enable **Hold space and slide up or down to move between lines** in Typing for vertical movement. The first direction sets the axis until you lift your finger.
- Slide left from **Backspace** to preview words for deletion. Slide back to cancel or release to delete. This is enabled by default and can be turned off in Typing.

## Touch suggestions

Enable **Show Hunspell suggestions on the touch keyboard** in the keyboard settings or Uke Control. Tap a suggestion to accept it and advance to the next word. The row adapts to the keyboard width. Turkish and English include starter phrases and next-word suggestions. Spelling uses the installed Hunspell dictionary for the selected layout.

Glide and completion share a compressed directed acyclic word graph built on first use. The keyboard maps its sealed, read-only index in memory and falls back to a private buffer if mapping is unavailable. Repeated scans can cache up to 192 KiB of decoded dictionary entries. Dense glide samples use a Kalman filter. ARM64 NEON and x86-64 SSE2 process four path comparisons together, with a scalar path on other targets.

Predictions run locally and use a short excerpt from the current paragraph. The keyboard saves no message history for prediction. Private fields, the lock screen and terminals exclude the suggestion row.
