# Uke firmware 3.0.304.0-31

Apply packaging.patch to the recipe from Dev build 11562333, then apply
optional-boot.patch inside the extracted uke-cdsp-pogo-runtime directory.
Repack Source15 without build outputs and rebuild the source RPM.

The boot-only commands accept only the running release. On a clean device
they can report unavailable CDSP and pogo firmware without publishing any
files. Explicit target verification, provisioning and imports stay strict.
