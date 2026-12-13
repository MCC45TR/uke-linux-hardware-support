# Uke Stage 1.0.1

Uke Stage groups windows on Plasma Wayland. It uses the distribution's KWin,
a Rust window model and Qt Quick previews. The settings application is available
in English and Turkish. The package is optional on both x86_64 and AArch64.

## Using Uke Stage

Install `uke-stage` through DNF and open **Uke Stage** from the application
launcher. Enable it and save. The optional **Uke Stage Motion** replaces the
standard minimize animation. Disable it from the same dialog to restore the
previous built-in animation settings. Leave it off when using another custom
minimize effect.

- Click a preview to switch groups. Shift-click or drag it right to join the
  current group. Drag a window to the left edge to remove it from the group.
- Use the wheel over a preview to reach additional groups. Move the pointer
  to the left edge to reveal a hidden strip.
- By default, windows of the same application appear together. Single-window
  mode cycles through its windows. Changing modes rebuilds groups.
- **Meta+Alt+S** pauses or resumes grouping. **Meta+Alt+Tab** returns to the
  previous group. **Meta+Alt+Left** sends a window to the strip. Shortcuts
  can be reassigned in System Settings under KWin.
- Groups last for the current session. Disabling grouping restores windows
  hidden by Uke Stage. Windows minimized manually stay minimized.

## Compatibility

Requires KWin 6.8, Qt 6 and KConfig 6.33 or later. OpenGL compositing supplies
live previews. A suspended application may show its last frame. The strip stays
hidden for fullscreen groups. Each output, virtual desktop and activity has
its own groups. Pinned, shared-desktop, always-on-top and transient windows
are excluded. Desktop activation depends on the Plasma containment and focus
policy. Plasma continues to manage desktop icons, panels and widgets.
