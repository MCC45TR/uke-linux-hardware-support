# Uke Control Core 3.73.1

The initramfs charger recognizes a cold USB start on POCO Pad X1 when the bootloader omits the boot mode. An explicit boot mode or recovery override takes precedence. Normal restarts with a connected cable continue to boot normally.

The kernel image must embed both the generator and display from a package providing `uke-control(offline-charge-pon-v1)`. Updating Control on the installed Fedora root alone leaves the embedded copy unchanged.

[Signed source and ARM64 package](https://copr.fedorainfracloud.org/coprs/build/11478967/). Physical cold-start verification is pending.
