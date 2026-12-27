# Uke Plymouth 1.4.1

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
password prompts. Physical keyboard input stays with Plymouth. The module
receives only the bullet count for that input.

## Touch unlock

An optional touch keyboard accompanies a single active systemd-cryptsetup
disk prompt during boot. It requires the native SPI touchscreen, one
identified internal panel in its native orientation and no active desktop
seat. The systemd request, expiry, process, socket and displayed question
must match. Only masked counts reach the label renderer. The touch agent
builds the reply in locked, non-dumpable memory, delivers it directly to
the original systemd request and clears it on exit. Changing displays,
physical typing, cancellation or loss of input ends the touch session.
The physical keyboard and console remain available.

Use ABC for capitals, #+= for punctuation, the wide underline for a space,
the left arrow to delete and OK to submit. The cross discards touch input.
The keyboard supports printable ASCII, Turkish letters, € £ ₺ and up to
256 UTF-8 bytes. Use a physical keyboard for other layouts. The theme
does not change storage encryption or request a passphrase on unencrypted
or automatically unlocked volumes. Early unlock requires an image that
includes the module, touchscreen driver and systemd-cryptsetup.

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

After five consistent progress reports spanning at least eight seconds,
the normal and technical views can show an approximate remaining time.
A stall, irregular progress, regression or stage change clears the estimate.
A confirmed kernel thermal shutdown has a dedicated power-off warning.

A rounded bar or sixteen dots show progress. The indicator sweeps while
waiting for a first boot estimate or an update without a percentage. Turning
off motion centres the indicator and applies percentage changes immediately.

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
credit the upstream translators. All 97 catalogs cover 46 messages. Uke adds translations where the source
catalogs lack a string. The theme re-reads LC_MESSAGES or LANG from the system
locale configuration when the root changes. Without a usable locale it retains
Plymouth’s language. The early initramfs can use a smaller set of fonts.

Xiaomi and Fedora artwork comes from the
[Nabu theme](https://github.com/MCC45TR/Nabu-Fedora-Rawhide-Builder/tree/67b6bb2398195bd026dae7e6258681a9c3420f08/packaging/copr/senemos-nabu-plymouth/source)
and retains the `LICENSE.Nabu` notice. The POCO outlines come from the
[POCO company logo on Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Poco_Smartphone_Company_logo.svg).
The letters use the original yellow (#FFD403) on a transparent background.
The theme includes the SVG and a raster for Plymouth's early image loader.
Run `./render-poco.sh` with ImageMagick and librsvg to regenerate the 312 × 96
asset from the SVG. On the O82 panel the framebuffer and native display driver
use the same pixel size. The early loader needs no SVG renderer.
All trademarks remain with their owners. Theme code and translated catalogs
use the GPL-2.0-or-later license.
