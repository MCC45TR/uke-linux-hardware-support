# Uke firmware 3.0.304.0-26

The uke-firmware package includes uke-oem-firmware 1.0.0 for POCO Pad X1.
It uses the OS4.0.4.0.XOZCNXM firmware-only archive supplied locally by
the owner. Keep about 1 GiB free under /var/lib.

```sh
sudo uke-oem-firmware stage < fw_uke_uke-ota_full-OS4.0.4.0.XOZCNXM-user-17.0-0f9e60cb21.zip
sudo uke-oem-firmware verify
sudo uke-oem-firmware audit
```

Staging verifies the archive and each of 22 images against the packaged
catalog before publishing the set under /var/lib/uke-oem-firmware.
Repeated imports check the existing files. The audit reads the corresponding
image length on both UFS slots. Exit status 3 reports a difference. A match
does not certify boot compatibility, rollback or recovery. The tool and RPM
transaction leave partitions, slot selection and running firmware unchanged.
Keep the existing system until an independent recovery path and an OEM
transition have been qualified for this device.
