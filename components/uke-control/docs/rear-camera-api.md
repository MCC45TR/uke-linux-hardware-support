# POCO Pad X1 rear-camera API

Run these commands with access to the rear media device and the DMA heap. The
camera is acquired for the command and released on exit. An existing capture
session must release it first.

```sh
ukectl camera measure --json
ukectl camera measure --frames 10 --json
ukectl camera autofocus --json
```

Each line on standard output is an object with the schema
`org.uke.control.camera.v1`. The capture sequence and sensor timestamp identify
the measured frame. `--frames` accepts 1 through 120. No images are saved.

- `exposure` reports the libcamera exposure time and frame interval in
  microseconds, analogue and digital gain as factors, and the libcamera
  `AeState` value.
- `colour` reports the libcamera white balance state, estimated colour
  temperature in kelvin, and the red and blue gains relative to green.
  Missing metadata fields have the value `null`.
- `preview` describes samples of the processed RGB preview. Its 16 luma bins
  cover successive intervals of 16 code values, from 0 through 255.
  `rgb_mean` lists red, green and blue means in that order. The shadow and
  highlight fractions cover luma codes 0–4 and 251–255 respectively.
- `focus` is included after the one-shot focus request. It reports the backend,
  result and elapsed search time in milliseconds. The V4L2 fallback measures
  contrast in the central half of the image and controls the rear lens through
  `V4L2_CID_FOCUS_ABSOLUTE`. It restores the starting position when it cannot
  confirm a focus result. The reported position uses the lens driver's units.

Exit status 0 denotes a completed measurement or a confirmed focus. Exit
status 2 denotes a completed autofocus attempt without confirmed focus.
A device or capture failure emits an object with an `error` field and exits
with status 1. Invalid arguments exit with status 64.
