# Uke Stage 1.1.0

Uke Stage groups windows on Plasma Wayland. It uses the distribution's KWin,
a Rust window model and Qt Quick previews. The settings application is available
in English and Turkish. The package is optional on both x86_64 and AArch64.

## Using Uke Stage

Install `uke-stage` through DNF and open **Uke Stage** from the application
launcher. Enable it and save. The optional **Uke Stage Motion** replaces the
standard minimize animation. Disable it from the same dialog to restore the
previous built-in animation settings. Leave it off when using another custom
minimize effect.

- Click a preview to switch groups. Right-click, Shift-click or drag it right to join the
  current group. Drag back to cancel. Move a window to the left edge to detach it.
- Swipe vertically or use the wheel over a preview to reach additional groups. Move the pointer
  to the left edge to reveal a hidden strip.
- By default, windows of the same application appear together. Single-window
  mode cycles through its windows. Changing modes rebuilds groups.
- The actions for pausing, returning to the previous group and detaching a
  window start unassigned. After enabling Uke Stage, open the Shortcuts tab
  and search for **Uke Stage** under KWin in KDE Shortcuts. The upgrade clears
  only the three original single assignments and preserves custom bindings.
- Adjust preview size, the visible group limit and transition duration in
  Uke Stage. The strip also limits the count to the available screen height.
- Groups last for the current session. Disabling grouping restores windows
  hidden by Uke Stage. Windows minimized manually stay minimized.

## Compatibility

Requires KWin 6.8, Qt 6 and KConfig 6.33 or later. OpenGL compositing supplies
live previews. A suspended application may show its last frame. The strip stays
hidden for fullscreen groups. Each output, virtual desktop and activity has
its own groups. Pinned, shared-desktop, always-on-top and transient windows
are excluded. Desktop activation depends on the Plasma containment and focus
policy. Plasma continues to manage desktop icons, panels and widgets.
