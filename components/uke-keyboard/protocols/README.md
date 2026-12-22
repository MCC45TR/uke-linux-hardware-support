# Wayland protocol

`input-method-unstable-v1.xml` comes from
[wayland-protocols 1.45](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.45/unstable/input-method/input-method-unstable-v1.xml).
It retains the upstream copyright and license. Its SHA-256 is
`e04464e22eee9ac67e21c3316c8bb47293656902c2f26b91ebdd8b40eeba03a0`.
The requirements for the input-method and input-panel interfaces come from
this XML. The Rust bindings are generated at build time.

The PC keyboard and touchpad use KWin's virtual input device on the
selected input method's inherited Wayland socket. The protocol is
[`fake-input.xml` from KDE Plasma Wayland Protocols](https://github.com/KDE/plasma-wayland-protocols/blob/cd65734cccdf2c60b2e446b0e6416400e697755d/src/protocols/fake-input.xml).
Its SHA-256 is
`89f4ada4a1f09168a4528f47c0495e3f89dc2a25e8b23f4539ed3f5110eff708`.
The same definitions are used for the isolated KWin input fixture.

The keyboard reads output replication from
[`kde-output-device-v2.xml`](https://github.com/KDE/plasma-wayland-protocols/blob/cd65734cccdf2c60b2e446b0e6416400e697755d/src/protocols/kde-output-device-v2.xml).
Its SHA-256 is
`710d2474e846dfcb20dfa8b84ddcac28be24386d2c8910c5c462a88aa2807c06`.

Output placement transactions use
[`kde-output-management-v2.xml`](https://github.com/KDE/plasma-wayland-protocols/blob/cd65734cccdf2c60b2e446b0e6416400e697755d/src/protocols/kde-output-management-v2.xml)
with SHA-256 `93a796b716324e19224bd0fb2cb296aaff8b28df07506b648fad46ebb482bb1b`.

Static laptop window placement uses
[`plasma-window-management.xml`](https://github.com/KDE/plasma-wayland-protocols/blob/cd65734cccdf2c60b2e446b0e6416400e697755d/src/protocols/plasma-window-management.xml)
on the selected input method's Wayland connection. Its SHA-256 is
`84251559f0396864aaa3f90ae232b82b3b99ad03d74c9527ca5df7da0fe21dc2`.

Optional keyboard backdrop blur uses
[`ext-background-effect-v1.xml` from Wayland Protocols](https://github.com/wayland-mirror/wayland-protocols/blob/309f384d8811c424cee01fd91612c0c1b176ae36/staging/ext-background-effect/ext-background-effect-v1.xml).
The unmodified MIT-licensed XML has SHA-256
`e463b7863c97d7be05489b52b15cd0b3a5d8290b51340f62023b47d03b4217e3`.

Word deletion gestures use `ext-data-control-v1.xml` from the Wayland Protocols
staging directory bundled with wayland-protocols 0.32.13. Its SHA-256 is
`293deba5dfdb974fbcf8dcf891a30a51a36a8bba0047dc6bdf6a03194089b7fb`.
During a swipe the keyboard checks for primary selection changes and discards
all offers without requesting clipboard or selection data.
