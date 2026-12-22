# Uke EIS calibration on a development PC

These tools use the same gyro decoding and rotation math as the camera.
They require Node.js, a C++20 compiler, Qt 6 Gui, OpenCV 4 and pkg-config.
Use the camera source after the RPM prep step. Keep all images, sensor
logs, proprietary files and profiles in a private directory.

1. Run `bash build.sh PREPARED_SOURCE OUTPUT` and `node check-rate.mjs`.
2. Run `node o82-tuning.mjs TUNED_BIN` on the matching original O82
   tuning file from OS3.0.304.0.WOZMIXM. The reported rate is a request.
   The OV13B10 reference is for comparison only on a device without
   400 Hz. Never substitute a nearby frequency or the other camera.
3. Collect paired views of a flat 10 by 7 square target with fixed sensor
   geometry, flips and ISP crop, on the same boot. Hold still at each end
   of a turn. Use distinct tilts and at least two independent axes.
4. Run `node fit-optical-calibration.mjs CAPTURES_JSON OUTPUT/camera-lens-calibration OUTPUT/camera-axis-images`
   and save successful JSON output privately with umask 077. This produces
   lens intrinsics, distortion, signed gyro axes and residuals.
5. Run `node make-profile.mjs FIT TIMING PROVIDER NEW_OUTPUT` with the
   front fit, measured timing JSON and the PC build of uke-meeting-camera.
   The tool uses the provider's offline check, creates a new private file
   and leaves activation to the measured installation.

## Input contract

The capture manifest contains a relative or absolute `tuningFile`, an array
of `training` entries (at least six), an independent `verification` array
and `axisCaptures` with at least two pair paths. Image entries contain
`capture` (pair path) and `sequence`. Set `maximumLensRmsPixels`,
`maximumGyroGapNs`, `stationaryWindowNs`, `maximumEndpointRadPerSecond`
and a `checkerboard` object with `columns` 9, `rows` 6, `maximumPoseRmsPixels`,
`minimumPoseRmsSeparation`, `maximumRotationErrorRadians` and
`minimumRotationRmsSeparation`. Use decimal strings for nanosecond counts
in the capture manifest. Omitting the tuning file preserves the legacy fit.

Each pair carries `source` chart-optical, `frameClock` boottime, kernelRelease,
bootId, sensor, width, height, sensorFrameSize, ispCrop, rawFormat,
horizontalFlip, verticalFlip, requestedFrequencyHz, gyroLog and two frames.
Frame entries use path, sequence, startBoottimeNs, endBoottimeNs and
completionBoottimeNs. Images and the acquisition log must be siblings of
the pair file. Use the acquisition log format specified by gyro-log.cpp.

The independent timing JSON carries the identical `geometry` object,
`reprojectionLimitPixels`, `gyroRotationLimitRadians` and `timing` with
integer nanoseconds for exposureToCompletionNs, minimumFramePeriodNs,
maximumFramePeriodNs, submissionLeadNs, minimumSubmissionLeadNs,
motionHistoryNs, maximumGyroGapNs, maximumGyroAgeNs and maximumPredictionNs.
These values require measurement on the actual mode. Nominal frame rate,
Android frame delay and receiver SOF alone cannot supply them.

## SM7675 frame timing and independent rear calibration

Run `node ipp-pair.mjs CAPTURE_JSON` inside each private pair bundle. It
creates a new frame-pairs.json. The capture JSON contains geometry, bootId,
kernelRelease, csid, requestedFrequencyHz, readbackFrequencyHz, gyroLog,
anchors and frames. Use a fixed sensor mode, focus and exposure. Determine
the sensor from the active media route. Record two clock anchors bracketing
the capture with decimal strings tick, beforeNs, afterNs and integer
frequencyHz from the hardware time reference. Each of the two frames has
path, numeric index and sequence from DQBUF, decimal string timestampUs
from the same buffer and eventHex from the matching 64-byte little-endian
V4L2_EVENT_CAMSS_IPP_TIMING payload. Keep the event, image and motion
record on the same boot. Use `node check-ipp.mjs` to test decoding.

For an independent Linux measurement set linuxGyroHz to 416 and omit
tuningFile. Keep a separate manifest for each sensor and crop. This mode
outputs a measured optical fit tagged linux-iio. It does not produce an
O82 profile or enable a rear streaming provider. The O82 front path still
requires its matching tuningFile.

## Optical timing

For an effective exposure delay estimate add a delaySearch object to the
optical manifest. Capture at least three additional training pairs and one
independent verification pair. Use separate logs with complete coverage for
the entire search interval. Change angular speed during each pair while
keeping the whole stationary target in view. Fix focus, geometry, exposure
and frame mode. A single offset is valid only for the measured conditions.
It cannot correct per-row rolling shutter or recover hardware exposure
registers.

- training and verification are arrays of relative pair filenames.
- lowerNs, upperNs and stepNs are positive decimal strings for the search
  bounds and grid step. Use a whole number of steps, at most 4096.
- maximumErrorRadians bounds each pair's angular error.
  minimumSeparationRadians requires a distinct best training RMS error.
  Choose both from measurement accuracy before fitting.

The solver uses the measured camera axes to integrate the gyro between
shifted buffer completions. It compares that rotation with the relative
checkerboard poses. It rejects a minimum on the boundary, ambiguous delays,
missing coverage and excessive held-out error. measuredDelay contains the
effective exposureToCompletionNs and both RMS errors. Confirm on a second
run before assembling an active profile. Scheduler limits still require
independent measurement. No constants from the test fixtures are device
defaults.

Run the offline solver checks from this directory with MOTION set to the
prepared src/meeting/eis-motion-reference path and OUTPUT to a private
build directory.

```sh
node check-rate.mjs
node check-ipp.mjs
c++ -std=c++20 -I"$MOTION" check-delay.cpp "$MOTION/motion.cpp" -o "$OUTPUT/check-delay"
"$OUTPUT/check-delay"
```

### Recording the timing fields

Include `ipp-capture.h` from the private calibration client. Build against
the exported UAPI headers of the matching Uke kernel. Configure a dedicated
nonblocking multi-plane PIX file descriptor and call `ipp_subscription(fd, 1)`
before starting its stream. For every dequeued frame call
`ipp_record_frame(fd, &buffer, csid, &record)` before returning the buffer
to the queue. Supply the receiver index from the active route. Use only
the matching sensor and geometry for the whole stream.

On success store sequence, index, timestamp_us as the decimal string
timestampUs and event_hex as eventHex alongside the frame path. Negative
results leave the output untouched. Discard the frame for ENODATA during
receiver startup. Restart the measurement on other errors, including a
missing event, a different receiver or a stale sequence. Return buffers
on every path. After stream stop call `ipp_subscription(fd, 0)` and close
the descriptor. The helper never configures or starts a camera.

Check the encoder and decoder together on the build host.

```sh
cc -std=gnu11 -I"$EXPORTED_HEADERS/include" check-ipp-capture.c -o "$OUTPUT/check-ipp"
"$OUTPUT/check-ipp" > "$OUTPUT/records.ndjson"
node check-ipp.mjs "$OUTPUT/records.ndjson"
```
