# Keep windows inside the screen

Uke Control 3.98.0 includes an optional KWin script for Plasma. It is off by
default. Open **System Settings → Window Management → KWin Scripts**,
select **Keep windows inside the screen** and click **Apply**. Clear the
same checkbox to turn it off.

The command line uses the same setting in your account. Run without sudo.

```sh
ukectl display keep-windows-inside on
ukectl display keep-windows-inside status
ukectl display keep-windows-inside off
```

Use `status --json` to read the saved preference and whether KWin has the
script loaded. If KWin is unavailable, the saved preference applies at the
next Plasma login. Reopen the settings page after changing it externally.

When the work area changes, the script moves normal windows and dialogs
into view and shrinks resizable windows when needed. It remembers positions
relative to the output's work area for the current session. Full-screen,
maximized and tiled windows are left alone. A fixed-size window that cannot
fit keeps its size and its top left corner remains reachable.
