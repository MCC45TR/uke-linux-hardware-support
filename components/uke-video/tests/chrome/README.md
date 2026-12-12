# Google Chrome 4K60 HDR checks

Use the PC with Node.js 22 or later. Run `tablet-state.sh` as root over the
verified tablet SSH session before and after each run. Compare the boot hash,
approved kernel and slot, driver owner and hash, display and power state.
Check available resources before launching a dedicated stock Google Chrome
profile. Use one visible, fullscreen YouTube tab on the HDR output. Forward
that profile's loopback DevTools endpoint to the PC over SSH. Keep the
browser sandbox and the normal desktop settings. Close only the dedicated
test profile after use.

Start with a 3840×2160 VP9 Profile 2 10-bit BT.2020 PQ or HLG stream at
59.94 or 60 fps and 1× speed. The observer leaves playback controls alone.
Use a fresh private output path per run.

```sh
export PLAYBACK_ENDPOINT=http://127.0.0.1:LOCAL_PORT
node measure-youtube.mjs VIDEO_ID playback.json 120
```

A nonzero exit rejects the observation. Inspect the first sample and the
failure reason. The cumulative drop counter includes any losses before
sampling. An incomplete set of compositor callbacks cannot certify cadence.
The browser's HDR capability and the stream tags alone cannot verify the
physical display. Check the active compositor output and KMS signaling
independently.

For a separate encode workload, use the same video and append a codec
argument. Each run submits the decoded HDR frames directly to WebCodecs.
No video bytes are saved. Respect media access restrictions. A refused
configuration, unreadable frame or missing output metadata fails the run.

```sh
node measure-youtube.mjs VIDEO_ID vp9.json 60 vp09.02.51.10
node measure-youtube.mjs VIDEO_ID main10.json 60 hvc1.2.4.L153.B0
```

Hardware preference in WebCodecs cannot prove hardware encoding. Check the
actual Chrome GPU process and encoder queue activity independently. The
observer verifies timestamps and declared output format. Bitstream decoding
and image fidelity require separate verification.
