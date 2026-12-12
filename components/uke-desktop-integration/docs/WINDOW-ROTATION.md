# Windows after a screen rotation

1 December 2026. Package: `uke-keep-windows-inside`, recommended by
`uke-kde-plasma-meta`. The script is enabled by default and the package can be
removed.

## Problem

On Plasma 6.8.3 KWin left normal windows where they were when the Xiaomi Pad 7
was rotated. In portrait (806x1208 logical), all 6 normal windows of the test
session were partly outside the screen. Maximised windows were not affected.

## Change

A KWin script moves normal windows into the work area after the screen geometry
changes, reduces those that are too large, and restores their earlier place when
the screen is rotated back. Maximised, full-screen and tiled windows are left
alone. No KDE file is replaced.

Turn it off per user in System Settings > Window Management > KWin Scripts, or:

```sh
kwriteconfig6 --file kwinrc --group Plugins --key keep-windows-insideEnabled false
qdbus-qt6 org.kde.KWin /KWin reconfigure
```

## Validation

| Test | Result |
|---|---|
| Tablet, first version, 5 rotation positions | 0 windows outside |
| Tablet, current version, position after rotating back | restored |
| Tablet, size after rotating back | confirmed in use by the tester |
| Tablet, no user setting | script loads by default |
| Tablet, user setting `false` | script is unloaded; loads again when the setting is removed |
| RPM | source and binary package build; not installed on a tablet |

The tablet tests used a copy in `~/.local/share/kwin/scripts`.

## Limits

One Xiaomi Pad 7 with KWin 6.8.3. Not tested with an external display. A window
that cannot be reduced enough keeps its top left corner visible.

The script was prepared with the AI assistant Claude Code (Anthropic).
