# Uke Plymouth theme

The original Fedora Plymouth engine loads the Uke splash plugin. The tablet
logo comes from the live device-tree model on `xiaomi,uke`. POCO Pad X1 and
Xiaomi Pad 7 use their respective artwork. Unidentified models show Fedora
branding. Each display uses cached DRM geometry when available. Ambiguous or
missing dimensions use the 96-DPI fallback. A newly available display uses
the current splash state through Plymouth's display callbacks.

Offline updates show the provider's status and a percentage when it supplies
one. Reboot has a moving blue bar. Power off contracts a neutral bar and ends
its timer. A systemd failure changes the boot bar to red and displays the
service unit name below it while the splash is active. Passwords remain
masked. Plymouth's renderer supplies the available keyboard layout and Caps
Lock state. The charge-only boot screen is provided separately by Uke Control.

The `uke-plymouth` gettext domain includes every locale from KDE Plasma
Workspace 6.8.3 at `4302f699329ebb155097beaab2d5aabbb21e33b3`. Catalog comments
credit the upstream translators. Uke adds translations where the source
catalogs lack a string. Locale and font selection follow the system's
Plymouth environment. The early initramfs can use a smaller set of fonts.

The current Fedora RPM owner is `uke-core-meta`. Its compatibility
capabilities retain the previous theme name. A kernel build must explicitly
compose and verify the embedded copy. Updating the installed theme does not
change a written A/B boot image.

Xiaomi and Fedora artwork comes from the
[Nabu theme](https://github.com/MCC45TR/Nabu-Fedora-Rawhide-Builder/tree/67b6bb2398195bd026dae7e6258681a9c3420f08/packaging/copr/senemos-nabu-plymouth/source)
and retains the `LICENSE.Nabu` notice. The POCO wordmark is the original
[Xiaomi POCO site asset](https://i02.appmifile.com/930_operatorx_operatorx_xm/04/07/2024/3e49f982a9641e9f0e3e351927c61a77.png).
All trademarks remain with their owners. Theme code and translated catalogs
use the GPL-2.0-or-later license.
