# Uke desktop selections

21 November 2026. On Fedora Rawhide AArch64, `uke-cutefish-meta` selects
`cutefish-desktop` and the Uke session and first-account packages from
`mcc45tr/uke-linux-unstable`. The removable selection requires no KDE meta package.
Image composition controls display-manager activation and first-account setup.

25 October 2026: release `1.0.0-19` recommends Chromium rather than requiring
it. Default DNF weak-dependency handling installs it with KDE, while removing
the browser no longer requires removal of the KDE meta package. Browser data
and original Fedora packages are not modified by this metadata change.

The Plasma desktop and mobile profiles use Fedora’s `qt6-qtimageformats`
plugin for WebP images. Spectacle records video in WebM on the desktop.

Uke Control Qt 1.82.0 and later supply the Plasma widget. The existing
tray entry keeps its identifier when the Plasma profile is upgraded.

`uke-desktop-metas` records the console-first desktop policy. The optional
`uke-kde-plasma-meta` selects original Fedora Rawhide AArch64 Plasma applications.
It includes Discover's PackageKit backend, Dolphin plugins and administrative
access, KWrite, Chromium, display settings and the common desktop utilities.
Neither package contains a desktop application fork or a hardware service.

The Plasma selection includes original Fedora `plasma-login-manager` and
`kcm-plasmalogin`. It installs no login preset or display-manager activation scriptlet. On an
existing graphical installation, select the standard service explicitly:

```sh
sudo systemctl enable --force plasmalogin.service
```

Remove any previous display manager's explicit startup links before rebooting;
only one manager may run. Preserve the previous package for rollback during
validation. Sensor startup does not depend on a specific login manager.

24 October 2026: the Plasma selection keeps original Fedora `kde-connect` and
its session autostart. The packaged `uke-kdeconnect` firewalld policy permits
the distribution's KDE Connect service from private IPv4 ranges and IPv6
link-local/unique-local addresses, including networks in the `public` zone.
Other traffic continues through the existing firewall policy. No application
fork, extra daemon, automatic pairing or user autostart override is installed.
Installing, upgrading or removing the selection uses Fedora's firewall reload
macro; a reload retains connections and replaces runtime-only firewall edits
with permanent configuration. Globally routed and VPN-specific address ranges
need an administrator's explicit rule if they are used for KDE Connect.

To disable the packaged network permission, preserve an administrator override:

```sh
sudo firewall-cmd --permanent --policy=uke-kdeconnect --add-disable
sudo firewall-cmd --reload
```

The override survives package updates. Existing KDE Connect pairing records and
per-user autostart choices remain authoritative. Source/package validation and
actual discovery on the tablet are recorded separately.
1 November 2026. Unmodified original Fedora RPMs retain their provided helpers
and dependencies on the Fedora root, including GNU C++ helpers in console
profiles. Project components use C++ or shell. Recovery, initramfs and installers
remain Python-free. The Plasma selection remains independent of the Core
hardware selection.

The application list was compared with the Nabu KDE manifest and image profile at
[`03a5bdf09ce206410e7f7f1f97871110e66ffa82`](https://github.com/MCC45TR/Nabu-Fedora-Rawhide-Builder/tree/03a5bdf09ce206410e7f7f1f97871110e66ffa82).
Nabu hardware packages and first-run setup are excluded. Uke display,
touch, graphics and sensors require their own drivers and physical tests.

With Fedora `firewalld-filesystem` and `libxml2` installed on the build host,
run `make validate`, `make test-native` and `make srpm` for source and policy
checks. COPR's root `.copr/Makefile` builds both RPMs from this source family.
The optional Plasma RPM owns `plasma.json`, which records its exact application
selection for image composition. Install it explicitly on a Fedora graphical
root; installing the console metadata alone does not select Plasma.

As of 18 October 2026, the revised profile is a package candidate. RPM build, dependency
resolution, graphical application behavior and tablet hardware acceptance are
separate checks. Detailed test records remain in the private project journal.

### Plasma lock screen

Core Meta 1.8.1 includes day and night versions of the Fedora 45 artwork
sized for the 3200-pixel edge on Xiaomi Pad 7 and POCO Pad X1. The Plasma
desktop profile selects them on login only when the Fedora 45 image plugin
and default wallpaper are in use. Personal and site settings take priority.
The original files stay in place. A different wallpaper or a later Fedora
default takes effect without a migration. No background service is required.

The images are derived at build time from the Fedora Design Team's
[f45-backgrounds](https://src.fedoraproject.org/rpms/f45-backgrounds) and
distributed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
