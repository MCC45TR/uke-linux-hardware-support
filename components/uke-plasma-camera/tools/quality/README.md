# POCO Pad X1 camera tuning tools

These tools run on the development PC. Keep inputs, reports and profiles
in private storage. They are separate from the application RPM.

## Inspect the O82 directories

Run `node o82-isp.mjs FRONT_BIN REAR_BIN` on the two original tuning files.
The report groups directory names and counts references. Only the supported
file digests and sensor order are accepted. A directory name alone cannot
establish that the corresponding camera feature is active.

## Fit a colour correction profile

Use at least three distinct illuminants per sensor, with measured colour
temperatures in kelvin. Keep the sensor mode and processing chain fixed.
Record linear, black-subtracted, white-balanced RGB normalized to white
before applying a colour matrix. Use linear reference colours under the
same lighting. Exclude clipped samples. JPEG values are unsuitable.

Use one text file per illuminant with these first two lines, substituting the
actual sensor name and temperature.

```text
uke-linear-v1 ov08d10 4400
split patch camera_r camera_g camera_b target_r target_g target_b
```

Each row has a split (`fit` or `holdout`), a unique patch identifier and six
numbers strictly between zero and one. Use at least six patches in each
split. Choose different target colours for fitting and validation. Both sets
must span two independent directions in (red − blue, green − blue). Supply
the measured charts for one camera at a time.

```sh
umask 077
g++ -std=c++20 -O2 fit-colour-matrix.cpp -o /path/to/private/fit-colour-matrix
node test-colour.mjs /path/to/private/fit-colour-matrix
/path/to/private/fit-colour-matrix ov08d10 front-result front-{a,b,c}.txt
/path/to/private/fit-colour-matrix ov13b10 rear-result rear-{a,b,c}.txt
```

Each new directory contains one sensor-named SoftISP YAML file. The tool
retains the existing black level policy and orders matrices by temperature.
For each illuminant the candidate must reduce held-out RMS error without
increasing the worst error or clipping a measured channel. The reference
matrix matches the two firmware profiles in release 3.0.304.0-25. Recheck
it before using this comparison against other firmware revisions.

Validate intermediate lighting, neutral grey, overall exposure and skin
tones independently on the device before packaging a profile. The tool
never installs the output or changes sensor calibration.
