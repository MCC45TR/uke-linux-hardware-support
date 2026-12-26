# Uke Plymouth 1.3.0

Fedora Plymouth loads the Rust `uke-physical.so` module through its public
splash interface. A C adapter uses the distribution's callback table, image
and label APIs and read-only cached DRM connector data. The Rust state
machine chooses the stage, language, display geometry, animation and damage
area. The theme does not open a modesetting session or change backlight
levels. Short fades change artwork opacity while the display driver owns the
physical power transition. They never delay system shutdown.

POCO Pad X1 and Xiaomi Pad 7 use the matching logo when the device tree also
identifies `xiaomi,uke`. Unknown models use Fedora artwork. Missing or
ambiguous physical dimensions use 96 DPI. A display added during startup
receives the current frame. A detected internal display takes priority for
password prompts. Plymouth owns keyboard input and gives this module only
the number of password bullets. Physical keyboards and console fallback
continue to work.

## Configuration

Use the startup screen in Uke Control or inspect the current options with
`/usr/libexec/uke-splashctl show`. The administrator can apply a selection
with `pkexec /usr/libexec/uke-splashctl set profile=normal motion=1`.
The helper accepts only the enumerated keys and values in `settings.rs`.
It atomically writes `/etc/plymouth/uke.conf`. The installed theme reads
system settings on activation and when Plymouth notifies it of the new root.
Early boot can use defaults until system configuration is available. A
written A/B image changes only through the existing kernel composition and
verified delivery process. Saving a theme preference never stages a slot.

## System transitions

The splash displays the provider's percentage within a stage. It waits for
a separate result at 100 percent. An absent or invalid percentage selects
an indeterminate indicator. Uke Control supplies confirmed offline and A/B
events. The optional battery line uses power-supply attributes at activation
and on update progress, with a rate limit. Service failure notices omit unit
names except on the technical profile's primary display. Recovery and
bootloader labels describe the selected restart target while Linux still
owns the panel. They cannot confirm that the target has started.

The theme and settings helper ship together in `uke-core-meta`. For a local
test, in an empty build directory run `bash PATH/TO/plymouth-uke/build.sh build`
then `bash PATH/TO/plymouth-uke/build.sh test`. Use Fedora Plymouth development
headers, libdrm, the standard label plugin, Rust, GCC and Clang with their
sanitizer runtimes. No Cargo registry access is required.

The `uke-plymouth` gettext domain includes every locale from KDE Plasma
Workspace 6.8.3 at `4302f699329ebb155097beaab2d5aabbb21e33b3`. Catalog comments
credit the upstream translators. Uke adds translations where the source
catalogs lack a string. Locale and font selection follow the system's
Plymouth environment. The early initramfs can use a smaller set of fonts.

Xiaomi and Fedora artwork comes from the
[Nabu theme](https://github.com/MCC45TR/Nabu-Fedora-Rawhide-Builder/tree/67b6bb2398195bd026dae7e6258681a9c3420f08/packaging/copr/senemos-nabu-plymouth/source)
and retains the `LICENSE.Nabu` notice. The POCO wordmark is the original
[Xiaomi POCO site asset](https://i02.appmifile.com/930_operatorx_operatorx_xm/04/07/2024/3e49f982a9641e9f0e3e351927c61a77.png).
All trademarks remain with their owners. Theme code and translated catalogs
use the GPL-2.0-or-later license.
