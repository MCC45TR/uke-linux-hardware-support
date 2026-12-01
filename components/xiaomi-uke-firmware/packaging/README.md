# Packaging admission

Add distribution-native rules only after the component's Uke source and payload
contract is reviewable. Do not publish empty runtime packages as hardware support.

For firmware release 19, run `bash compose-iris-compat.sh SIGNED-RELEASE-18-SRPM
NEW-INPUT-DIRECTORY` and build the resulting recipe in COPR. The existing
Iris firmware file remains under `qcom/uke/video/`. The RPM creates the path
requested by older kernels at the end of the transaction when it is absent.
