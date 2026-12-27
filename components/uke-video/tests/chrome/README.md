# Google Chrome 4K60 playback checks

Use the PC with Node.js 22 or later. Run `tablet-state.sh` as root over the
verified tablet SSH session before and after each run. Compare the boot hash,
approved kernel and slot, driver owner and hash, display and power state.
Check available resources before launching a dedicated stock Google Chrome
profile. Use one visible, fullscreen YouTube tab on the selected output. Forward
that profile's loopback DevTools endpoint to the PC over SSH. Keep the
browser sandbox and the normal desktop settings. Close only the dedicated
test profile after use.

The default test requires a 3840×2160 VP9 Profile 2 10-bit BT.2020 PQ or HLG
stream on an HDR display. For the SDR test, select a VP9 Profile 0 8-bit
BT.709 stream and use `--sdr`. Both modes require 59.94 or 60 fps at 1×
speed. The observer leaves playback controls alone.
Use a fresh private output path per run.

```sh
export PLAYBACK_ENDPOINT=http://127.0.0.1:LOCAL_PORT
node measure-youtube.mjs VIDEO_ID playback.json 120
node measure-youtube.mjs --sdr VIDEO_ID sdr.json 120
node measure-youtube.mjs --sdr VIDEO_ID endurance.json 9000
```

Playback accepts 60 to 10800 seconds. The last example covers 2.5 hours in
one continuous observation. Select a stream with enough time remaining and
keep the target fullscreen and visible throughout. A recorded interruption
includes the media time, the frames counted by Chrome and the playable buffer
at that instant. The separate WebCodecs test accepts 60 to 240 seconds.

A nonzero exit rejects the observation. Inspect the first sample and the
failure reason. The cumulative drop counter includes any losses before
sampling. An incomplete set of compositor callbacks cannot certify cadence.
Use `frames.unobservedSubmissions` to count submissions between callbacks.
For gaps of at most two seconds, the observer compares the submission counter
with the media timestamps at 59.94 and 60 fps. Both rates must yield the same
interval count and at least one must fit within 2 ms. The report records
`missingIntervals`, `extraSubmissions`, the first mismatch and the number of
intervals it could not classify. Keep these estimates separate from Chrome's
drop count. A submission alone cannot prove that a panel displayed the frame.

The browser's HDR capability and the stream tags alone cannot verify the
physical display. Check the active compositor output and KMS signaling
independently.

For a separate encode workload, use the same video and append a codec
argument. Each run submits the decoded frames directly to WebCodecs.
No video bytes are saved. Respect media access restrictions. A refused
configuration, unreadable frame or missing output metadata fails the run.

```sh
node measure-youtube.mjs VIDEO_ID vp9.json 60 vp09.02.51.10
node measure-youtube.mjs VIDEO_ID main10.json 60 hvc1.2.4.L153.B0
node measure-youtube.mjs --sdr VIDEO_ID avc.json 60 avc1.640034
```

Hardware preference in WebCodecs cannot prove hardware encoding. Check the
actual Chrome GPU process and encoder queue activity independently. The
observer verifies timestamps and declared output format. Bitstream decoding
and image fidelity require separate verification.

## Iris completion timing

Use Node.js on the host. Match a bounded, private trace to the chronological
driver log from a single direct VP9 session. Use the default for Profile 2 or
`--sdr` for Profile 0. Both the VB2 completion and the driver must report the
exact byte count for the selected format. Qualify the source
and Chrome decoder with the playback observer first. The timing report
does not count presented or dropped frames.

The trace input contains one `Iris_minor N` record, `TRACE_READY`, per-CPU
`TRACE_LOSS 0` records, monotonic ftrace output and `TRACE_DONE`. Filter
V4L2 QBUF to OUTPUT_MPLANE and DQBUF to CAPTURE_MPLANE on the decoder node.
Include VB2 CAPTURE completion for the same queue. Begin and end on complete
operations. Use the isolated unit's `iris-vaapi:` lines with driver debugging
enabled only for this bounded diagnostic. Keep the trace and journal private.

```sh
node iris-timing.mjs capture.trace chronological.log
node iris-timing.mjs --sdr nv12.trace nv12-chronological.log
node --test *.test.mjs
```

The report splits QBUF to VB2 completion by the VP9 show flag. It measures
VB2 completion to DQBUF separately. The median averages the two middle
observations for even counts. The 95th percentile uses nearest rank.
An operation over the 60 fps interval can be absorbed by the player queue.

`queueToDequeue` covers all complete input/output pairs. A second CPU can
dequeue after the kernel releases the done-list lock and before the completion
tracepoint runs. The tool reports that delay in `dequeueBeforeDone` and omits
those pairs from the separate service and delivery distributions. Both events
must still match the same slot and token, with distinct CPUs and monotonic
timestamps. Missing events or trace loss invalidate the measurement.

## Hardware engine snapshots

In the same unlocked tablet session, take a read-only snapshot just before
playback and another after the measured interval, while the same dedicated
Chrome GPU process is alive. Get its PID from Chrome's task manager. Run the
following command on the tablet with the script sent over SSH.

```sh
sudo bash tablet-engines.sh CHROME_GPU_PID
```

Compare DRM GPU time only for matching client IDs and compare interrupt
counts only within the same boot. File descriptors identify interfaces opened
by Chrome. The interrupts are system-wide and other clients can contribute.
Keep workloads separate. A bound EVA driver alone cannot demonstrate motion
estimation. Check DME frame deltas and the relevant driver completions.
Discard partial output on a nonzero exit, resume or GPU process replacement.

## Cross-check the visible YouTube statistics on the PC

For fullscreen VP9 SDR playback in an ordinary browser without a debugging
port, open the player's Stats for nerds panel. Capture a single uninterrupted
run. Record the panel fields every two to five seconds with the same monotonic
clock on the device. Store observations privately. Keep only the viewport
and counters, current and optimal formats, codecs, color, connection speed,
network activity, buffer health and optional latency durations, in that order.
Omit identifiers, URLs, tokens, page content, account data and raw UI trees.

Each line contains the clock in seconds, one space and a JSON array of the
visible values. A synthetic record illustrates the format.

```text
10.00 ["1280x720*2.50 / 0 dropped of 10","3840x2160@60 / 3840x2160@60","vp09.00.51.08.01.01.01.01.00 (315) / opus (251)","bt709 / bt709","44000 Kbps","0 KB","8.20 s"]
```

Run the check on the PC. Set the minimum interval to 60 through 10800 seconds.

```sh
node screen-stats.mjs PANEL_LOG 9000
```

The check rejects a nonzero initial or later loss, an unchanged or reset
frame count, empty buffer, viewport or format change, missing audio track,
invalid clock, observation gaps over 5.5 seconds and an insufficient interval
or frame count. It compares
the full counter history with a single 60 or 60000/1001 fps clock and rejects
more than 2.5 seconds of drift. A repeated reading only bounds the time
the counter looked unchanged. Stop on advertisements, seeks, rate changes,
pauses or a change of video, visibility or fullscreen state. Never splice
separate intervals. Check player identity, hardware decoding, frame delivery
and the output state independently. The panel cannot resolve individual
presentation times or prove the decoder type. An audio codec identifies
a track. Check that the player and stream are unmuted, the intended sink
is running and the sound is audible separately.

For a verified live broadcast, use `node screen-stats.mjs --live PANEL_LOG 9000`.
Some live panels omit the color row. When it is absent, place the connection
speed directly after the codecs. The report records `color` as `null`.
Confirm that the live player control belongs to the selected stream
separately. Keep the standard format for on-demand videos.

For a physical transfer from the 3840×2160 external output at scale 1 to
the 3200×2136 panel at scale 2.5, record the timestamps bracketing the
single output change on the same boot clock as the samples. Use
`node screen-stats.mjs [--live] --handoff BEGIN END PANEL_LOG SECONDS`.
The transition between the last external and first internal sample must
overlap the recorded operation. Require at least two samples on either
side. A second change, missing transfer or intermediate viewport fails.
The same clock, buffer checks, loss and audio track requirements span the
entire interval. Verify the output modes, automatic system audio route
and uninterrupted presentation separately.

### Check the media clock and buffered range

For each frame panel sample, save the player state, position in seconds and
current buffered range from the same observation. Use the same monotonic
timestamp text and order in both files. Keep a final error or reset row, even
if it contains no buffer. Include only these redacted fields.

~~~text
10.00 [" s:4"," t:0.00"," b:0.000-5.316"]
~~~

Run both checks together on the PC.

~~~sh
node playhead.mjs [--live] [--handoff BEGIN END] PANEL_LOG POSITIONS_LOG SECONDS
~~~

This check accepts the observed playing state 8 and allows state 4 for
the initial sample only. Treat any other code as unverified. It requires
a moving playhead inside the recorded range, the full requested media
duration, at most 2.5 seconds of drift over the interval and all frame checks.
A position reset invalidates the duration and drift estimates. If the frame
panel disappears, any remaining row counts appear only as partial evidence.
The longest repeated position includes the first and last sampled buffer
endpoints. A repeated reading bounds the observed hold. It cannot establish
a transport error, identify a server decision or rule out shorter skips.

### Compare video presentation intervals

On the PC, use a short Chrome startup trace from a dedicated 3840×2160
60 fps media test. Record the media category in legacy JSON with trace
processor statistics. Keep the trace private. Ordinary profile content
and account sessions should stay out of this capture.

~~~sh
node frame-feedback.mjs TRACE.json.gz
~~~

The input can also be uncompressed JSON, up to 96 MiB after decoding.
The report requires one video submitter and a constant opaque NV12 or
P010LE format. Verify VP9, frame rate and output independently. The tool
pairs media timestamps and resource quads with the matching
VideoFrameSubmitter feedback. It reports the following measurements.

- The trace's frame drop count and attempts without a resource quad.
  Repeated attempts for the same previously submitted picture are
  counted separately.
- Missing 60 fps timestamps across submitted pictures and across the
  subset with feedback. At the end of the trace, some submissions can
  still be pending.
- Intervals in microseconds between adjacent media pictures, including
  the count of intervals lasting at least 25 ms. The report keeps the
  first interval in the full series. The additional afterFirst section
  separates the effect of a poster frame held before playback.

A successful exit means the trace could be analyzed. Compare these
diagnostics with uninterrupted player counters, the media clock,
physical display timing and audio. Browser feedback alone cannot
establish optical presentation or zero frame loss.

For a single compositor thread, add `--deadlines` to compare the requested
video window with the interval between successive window starts. Both
distributions are in microseconds. `outsideRounding` counts windows whose
width differs from the median start interval by more than one microsecond.
Use this with drop and feedback counters. A mismatch alone cannot identify
the cause of a missed picture.

For a continuous test with one audio stream, add the audio clock report.

~~~sh
node frame-feedback.mjs --audio-clock TRACE.json.gz
~~~

Use one player, one audio thread and a constant audio callback size. The
report takes the median interval between Chrome's audio delay timestamps
as the callback period. It adds each queued delay to its timestamp, then
compares successive changes in that sum with the observed period.
`delayUs` and `stepErrorUs` show the minimum, lower median and maximum
in microseconds. `largeSteps` counts deviations of at least half a 60 Hz
frame period in either direction.

`dropsWithinOneFrame` counts dropped frames reported within one 60 Hz
period after such a change, including simultaneous events. Overlapping
windows count a drop once. `dropsOutsideAudio` counts drops reported
before the first or after the last audio callback. Both remain part of
the full drop count. These observations establish timing only. Check
audio routing, actual playback and renderer stalls independently.

## System audio during a display change

Use the active desktop user on the unlocked tablet. Identify the audio
service PID in the controlled Chrome session from its uncorked playback
stream. Run the following command over the existing SSH connection in
that user's desktop environment. Keep the system output selection intact.

~~~sh
bash tablet-audio.sh CHROME_AUDIO_PID
~~~

Capture once during playback, then just before and after switching
outputs. The check reads the local PulseAudio-compatible server and
PipeWire. It rejects a pinned target, mute, zero channel volume,
a different default, an inactive graph or a change of stream or sink
during a sample. It requires two distinct active channel paths. It
reports only object serials, an output category, the link count and
sample timing. HDMI1 and the tablet speakers are recognized explicitly.
Other outputs remain eligible when the system selects them.

For HDMI1 and the built-in speakers, the following optional check
also measures playback progress at the selected ALSA device.

~~~sh
bash tablet-audio.sh --pcm CHROME_AUDIO_PID
~~~

It verifies the running graph before and after two reads of the
playback status one second apart. The hardware pointer must advance
at the configured sample rate within two periods plus 40 ms. The
application pointer must advance within one buffer of that change.
A restarted stream, a changed mapping or a change in the optional
XRUN counter invalidates the measurement. The check reads no audio
samples and changes no settings. Pointer movement also occurs with
silent samples. For other devices, use the graph check above.

Compare stream serials across the handoff and verify that the system
output is available on the active display configuration. The same
serial demonstrates stream continuity across snapshots. Inspect audio
errors and verify audible playback separately. A snapshot cannot rule
out a gap between measurements.

### Sequential 4K60 WebCodecs test

Run `node codec-page.mjs > codec.html` on the development PC and open the
generated page in a dedicated Google Chrome profile. It needs no account
or network access. The AVC test uses a BT.709 ramp in I420 or NV12.
HEVC Main 10 uses I420P10 with BT.2020 and PQ. The page defaults to
40 Mbit/s CBR, 60 fps and 480 frames. Test VBR separately. Some
accelerators offer CBR alone. The request sent to the support check and
the encoder is identical. There is no automatic rate or codec fallback.
Select the 30 fps control separately to investigate a rate
limit. A 30 fps result cannot qualify 60 fps playback. Encode finishes
and closes before decode starts. The coded
chunks stay in memory, limited to 96 MiB. The software control is separate.

The test rejects a visible 8-bit HEVC Main 10 result. An opaque output
requires independent confirmation of the actual pixel format. The page
does not copy GPU frames back to the CPU for format detection.

`complete` means that the test received every submitted timestamp, the
expected profile, dimensions and color. It does not prove real-time
delivery, hardware selection, or image quality. Compare the first output
latency, subsequent gaps and elapsed time for each stage. The reported
`encodeFps` and `decodeFps` include startup and drain. The timing fields
also give the cadence between the first and last output. Inspect the
Chrome process and Iris device activity in each window independently.
A rejected WebCodecs configuration remains unavailable even when the
native VA test passes. Keep the separate YouTube playback checks for
real presentation, HDR output and network stalls.

## Comparing whole-device energy

Use `energy-window.mjs` on the PC. Supply two observations of the same
verified workload on one boot, including the expected and completed frame
counts, drop and stall counts, and monotonic begin and end times in seconds.
The sample format is exercised in `energy-window.test.mjs`. Use signed
battery current in microamps, positive into the pack, and pack voltage in
microvolts. A USB contract or adapter rating cannot replace battery samples.

The comparison requires 30 seconds or more per interval, no external supply,
negative battery current, samples bracketing the interval and no gap over two
seconds. Keep the source, profile, display, brightness and settings constant.
The initial readings must agree within three percentage points of charge,
one degree Celsius of battery temperature and five degrees Celsius of video
and GPU temperature. The measured frame rate must be within 1% of 60 fps.
These are measurement filters. Existing device thermal and charging limits
remain in effect.

The result integrates whole-device power with linear interpolation at both
ends and reports watts, joules and millijoules per frame. Keep repeated
trials and their spread. A single comparison cannot establish a power budget
or isolate the video engine's consumption.
