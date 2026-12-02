# Uke firmware profiles

The existing `uke-firmware` package supplies the default OS3 runtime files
and retained vendor/ODM assets. The optional `uke-firmware-profiles` tool
accepts the user-supplied POCO Pad X1 firmware-only archive
`fw_uke_uke-ota_full-OS4.0.4.0.XOZCNXM-user-17.0-0f9e60cb21.zip`.
It verifies the archive and exact file selection before publication. The
package contains the tool and its hash inventory.

## Automatic selection

At a cold boot on an admitted kernel, the service reads the active stock slot.
Its OS4 check matches the ABL, AOP, HYP and TZ image prefixes. For this cohort
it reads the matching modem, Bluetooth and DSP partitions and verifies every
firmware file before making the temporary profile visible to Linux drivers
and the SSC cache. This path reads the stock partitions directly and needs
no local ZIP. Other stock firmware uses the packaged profile. A manual
per-kernel trial and an administrator-configured kernel firmware path keep
their priority.

```bash
sudo uke-firmware-profile detect-stock
uke-firmware-profile status "$(uname -r)"
journalctl -b -u uke-firmware-auto.service
```

Automatic OS4 selection is admitted for 7.3.6-53-unstable and
7.3.6-54-unstable, which load the consumers after switch-root. The
`uke.firmware=packaged` boot argument or the local file
`/etc/uke/firmware-use-packaged` disables automatic selection at the next
cold boot. Use a packaged-profile boot before removing this package so
the active ADSP and SSC firmware remain a matched set. Stock firmware
detection and physical loading can be checked separately.

## Manual trials and build inputs

To examine or create builder inputs without selecting firmware on a device:

```bash
uke-firmware-profile stage /path/to/firmware.zip ./os4-firmware
uke-firmware-profile verify ./os4-firmware
uke-firmware-profile early-adsp ./os4-firmware ./os4-early-adsp.tar
```

For an admitted A/B trial, inspect `uke-control update status --json`. Use
the release of the inactive slot with `sudo uke-firmware-profile enable
/path/to/firmware.zip RELEASE`. This selects the complete ADSP and ADSP-DTB
sets, WPSS, the existing O82 Global board/regulatory data, MS12 Bluetooth,
the matching SSC plug-in and verified CDSP and CDSP-DTB for that kernel.
The previously accepted kernel
retains its default profile. Use the existing `uke-control set-slot next`
workflow to review and select the next boot. To return the trial kernel to
the packaged profile, boot the accepted default kernel and run
`sudo uke-firmware-profile disable RELEASE`. This also removes profiles for
inactive releases whose trial slot became unbootable. Status verifies disk contents.
The module loader and SSC cache consume the selected files on the next boot.
A release with an older profile can be switched back to its packaged firmware
with `disable` before creating the new profile. Disable selected profiles
before removing the package so the ADSP and SSC data continue to match.

The native CDSP importer verifies the selected higher-priority CDSP path
before a slot can be selected. It accepts the retained stock and OS4 modem
cohorts, with their matching local authentication image. Existing signed
firmware, display, GPU, touch, pogo, speaker and Iris payloads remain
available through their existing
providers. The profile records identities for the 22 OEM images. OEM startup
firmware is managed by the stock device update flow.

The firmware-only archive lacks Android vendor and ODM partitions. Changes
to fitted calibration, Android drivers and closed vendor services require
their own source and device evidence. Physical validation of the OS4 profile
is pending.
