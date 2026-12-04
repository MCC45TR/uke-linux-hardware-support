# Uke SoftISP companion

The [libcamera-uke 0.8.0-4 source build](https://copr.fedorainfracloud.org/coprs/build/11423481/)
packages an application-selected SoftISP module alongside Fedora libcamera
0.8.0-3.fc46. `uke-cam --app /absolute/path/to/application` selects the
module for that application. Fedora continues to provide libcamera and
its IPA sandbox.

For the SoftISP SRPM, use the upstream archive pinned as Source0 in
`libcamera-uke.spec`. Place the archive and the other inputs from this
directory in the RPM SOURCES directory. The PiSP patch comes from the
Fedora libcamera package. The tuning generator here matches the SoftISP
SRPM. The standalone lens-shading package uses its own source under
`src/calibration/`.
