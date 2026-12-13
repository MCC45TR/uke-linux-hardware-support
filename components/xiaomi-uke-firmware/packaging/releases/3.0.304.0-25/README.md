# Uke firmware 3.0.304.0-25

The fitted OV08D10 and OV13B10 default Software ISP profiles use a
neutral-preserving color rendition. Their tuning is shared by direct
libcamera clients and the standard libcamera PipeWire camera nodes.
The signed source RPM retains the cumulative firmware package inputs.

On 11 December 2026, both installed profiles opened their expected
sRGB stream on POCO Pad X1 with Linux 7.3.8-29. Both camera nodes also
delivered sRGB buffers through the stock PipeWire session. Full chart
calibration remains open. [Main COPR build](https://copr.fedorainfracloud.org/coprs/build/11476172/).
