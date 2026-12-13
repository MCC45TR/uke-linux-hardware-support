# Uke desktop media commands

On POCO Pad X1 in a Plasma Wayland session, run
`ukectl display content-refresh play FILE` with Fedora mpv. The session selects
a matching internal display mode when playback exposes a stable cadence and
renders fullscreen on the internal display. The session uses the same
resolution and a refresh rate at or below its starting preference. Use
`ukectl display content-refresh idle` for the desktop idle policy. End the
session to restore its owned display setting. The `restore` command recovers
an interrupted adjustment when the recorded mode and current output still
match.

`ukectl video iris-record NEW_FILE.mkv` uses the screen capture portal to ask
for one output or window. It records SDR H.264 at 1920 × 1080 and 30 frames
per second using the detected Qualcomm Iris encoder. Ctrl-C drains and
publishes the recording. Existing files are protected. This path records the
selected video stream. Audio and browser or streaming-client integration need
application-specific checks.

Run the display and recording commands as the graphical user.
