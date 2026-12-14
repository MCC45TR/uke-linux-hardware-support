# KStage 2.22.1

KStage groups windows on Plasma Wayland. It uses the distribution's KWin,
a Rust window model and Qt Quick previews. The effect settings are available
in English and Turkish. The package is optional on both x86_64 and AArch64.

## Using KStage

Install `uke-kstage` from Uke Dev or `kstage` from MCC Support through DNF. Open **Desktop Effects** in KDE System Settings,
enable **KStage** and apply. Click the gear on its row to configure it.
The settings show the installed and loaded versions. Apply a pending update by
starting a new Plasma session when KWin still has the previous version loaded.
While the effect is enabled, click **KStage** in the Plasma system tray or use
its **Toggle Stages** checkbox to turn Stages on or off. The **KStage — Toggle**
shortcut controls the same state. Turning Stages off restores windows hidden by
KStage and leaves its tray control available. Turning Stages on starts the open
windows in separate Stages. You can still join them manually. Change the startup
behavior under **Windows** if you prefer to keep existing groups. When you enable
the effect in System Settings, the active settings window stays visible.
Right-click the tray icon to open **All Stages** on the current display or
launch **KStage Settings** directly. Settings remain available while grouping
is paused.
Version 2 replaces the separate launcher and executable with this module.
Upgrading from `uke-stage` preserves effect IDs, shortcuts and preferences.
Under **Windows**, drag **Animation speed** toward **Fast** for shorter transitions
or **Slow** for longer ones. You can also type a duration between 100 and 500 ms
(default 285 ms). Choose an **Animation curve** for both the strip and window transitions.
Select **KStage Motion** in the gear dialog to animate transitions. Clear the box to restore your previous built-in
animation. For third-party minimize effects use Plasma's Animations page.

- Under **Placement**, select the left, right, top or bottom edge and align
  the strip along it. Enable **Center the + button on the right** to move
  it from the upper corner. Choose all
  displays, the current Plasma primary display or a named connector. Selecting
  a single display restores windows KStage hid on the others. A disconnected
  connector uses the primary display temporarily. Groups follow windows to
  the remaining display. With **Return Stages to a reconnected display**
  enabled, they return together when their screen comes back. Clear the option
  to keep them on the fallback display. KWin handles window placement on
  rotation. Clear **Show window icons** to
  hide application badges. The strip follows panel offsets and reduces its
  preview size or visible group count when the available edge is short.
  The virtual desktop and Plasma activity filters are independent and on by
  default. Clear either filter to include Stages from other workspaces.
  Selecting a window in another workspace switches to that workspace.
- Live window previews retain their aspect ratios. The strip adjusts the space
  each preview occupies along the display edge to keep neighbouring windows close.
  Hover a group to pack its windows inward from the screen edge at their
  own widths or heights. Moving away stacks them again.
  **Preview corner radius** rounds staged previews in 2-pixel steps from
  0 to 12 logical pixels.
  Click an application badge to pick one of that application's open windows
  within the selected workspace scope.
- Press **+** on a preview to add it to the current Stage. Clear **Show the +
  button** in the location settings to hide this control. Turn off
  **Tile windows automatically when adding to a group** under **Windows** to keep
  the windows' positions and sizes. With tiling enabled, larger groups use a grid. Switching away and back restores the group together. You can resize
  the windows afterwards. Applications may enforce minimum or fixed sizes.
  **Set aside** parks the whole group even when no other previews remain.
- Click a preview to switch groups. Shift-click or drag it inward
  to join without rearranging. The preview grows under your finger as you
  pull it out. Release to open it from that position or drag back to cancel.
  Drop a window on **Separate window** at the strip to set it aside in its own Stage.
  Drop on an existing preview to join that group and arrange its windows.
  You can also hold a dragged preview over another card for 600 ms to merge,
  or release the preview onto that card. Only the dragged window joins the group.
  Moving away before the progress bar fills cancels the wait.
  On a scrollable strip, hold the preview briefly before dragging by touch. The screen edge remains available for Plasma tiling.
  Click **Separate window** above **Set aside** to detach the active window,
  or assign the **Detach window** shortcut.
- Drag files or folders over a preview. The preview expands and the Stage opens
  after a short hover. Keep dragging into the destination window to drop the
  items where the application accepts them. If the drag is canceled or ends
  without an accepted drop, the previous Stage opens again.
- Drag a Plasma Task Manager application onto a card to join that Stage,
  or onto **Separate window** for its own Stage. A pinned launcher can start its installed
  application before grouping the new window.
- Under **Drag and drop**, enable **Open dropped .txt files in the default
  application** to reveal an **Open .txt file** target during a file drag.
  Drop local text files on that target to open them with the default
  plain-text application. The setting starts off.
- Open **All Stages** from a card's context menu or assign its shortcut in KDE
  Shortcuts. This shows the current virtual desktop on every attached display
  together, including displays outside the configured strip placement. When
  multiple displays are attached, their map follows the physical arrangement in
  Plasma settings. Click a display in the map to go to its Stage section.
  Click a window to open it, or drag it onto a different group on a KStage-managed display.
  Use the arrow keys to choose a window and Enter to open it. Turn off
  **Use keyboard navigation in the Stage overview** in **Shortcuts** to disable
  this interaction. Escape and the close button dismiss the overview. The
  window preview follows the pointer during a drag and returns on cancellation.
- Right-click or long press a parked Stage and choose **Show side by side** to
  temporarily arrange it beside the active Stage on that display. Select
  **End side by side** or press Escape to restore the previous positions and sizes.
  Both Stages keep their membership. The action uses the available work area and
  respects application minimum sizes.
- Choose **Split Stage** from a grouped card's menu or the scissors button in
  **All Stages** to give each window its own Stage. Apps stay open.
- Assign **Next window in Stage** and **Previous window in Stage** in the KStage
  **Shortcuts** tab to move focus within the active group. Both start unassigned.
- When a window requests attention, its visible frame or Stage preview gets a
  thin outline in the Plasma accent color. The outline pulses briefly and
  stays visible until the request clears. With animations disabled, the
  outline stays steady.
- Use the pin button on a window in **All Stages** to keep it visible while
  switching Stages in the same workspace. Press it again to release the window.
  The **Keep window visible** shortcut toggles the active window. Pins last
  while grouping is active.
- Swipe along the strip or use the wheel over a preview to reach additional groups. Move the pointer
  to the selected edge to reveal a hidden strip.
- Hold a card for a moment and drag along the strip to reorder it. Drag to either end to scroll further. Other cards move aside as you drag. The strip remembers application order per display,
  desktop and activity. Turn off **Remember card order across sessions** for
  session-only ordering. This clears previously saved positions.
- Long press or right-click a card to open, tile, group or close its window.
  Select **Reset order** to return to recent groups. In tablet mode, the menu
  and grouping controls use larger touch targets. Touch input also adapts the cards when the device is used outside tablet mode.
- By default, windows of the same application appear together. Single-window
  mode cycles through its windows. Changing modes rebuilds groups.
- The actions for pausing, returning to the previous group and detaching a
  window start unassigned. After enabling KStage, open the Shortcuts tab
  and search for **KStage** under KWin in KDE Shortcuts. The upgrade clears
  only the three original single assignments and preserves custom bindings.
- By default, **Fixed angle** and **Tilt cards together** align all cards on an
  edge with one display-sized perspective plane. Point to or touch a card to
  bring it forward while the neighbouring previews hold their angle.
  Clear **Tilt cards together** for individual perspective
  or select **Parallel** for flat cards. Set the angle to 5–60 degrees and card
  spacing to 0–64 logical pixels. Cards slide into place as groups
  change. The strip hides behind overlapping popups and returns when clear.
  Tap or drag the ten-stop slider to choose 70–160% in
  10% steps. The strip limits the visible group count to the available space.
  The animation speed slider selects 100–500 ms in 50 ms steps.
  With **KStage Motion** active, windows follow a curved path and gain or
  shed perspective while moving between the desktop and the strip.
- Swipe inward from the selected touchscreen edge to reveal a hidden strip for
  five seconds. Disable this gesture under **Windows** if another action uses it.
  Tap **+** to add a window or **Set aside** to move the whole group away.
- Groups last for the current session. Disabling grouping restores windows
  hidden by KStage. Windows minimized manually stay minimized.

## Compatibility

Requires KWin 6.8.4, Qt 6 and KConfig 6.33 or later. OpenGL compositing supplies
live previews. A suspended application may show its last frame. The strip stays
hidden for fullscreen groups. Each output, virtual desktop and activity has
its own groups. Pinned, shared-desktop, always-on-top and transient windows
are excluded. Desktop activation depends on the Plasma containment and focus
policy. Plasma continues to manage desktop icons, panels and widgets.
