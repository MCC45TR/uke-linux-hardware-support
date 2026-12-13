# Media playback in Uke Control

## Automatic playback

Applications and browsers that use the system GStreamer decoder registry
can play supported JOC streams without opening Uke Control. The fallback
decoder accepts independent, framed 48 kHz six-block E-AC-3 with JOC
objects and renders stereo on the application's normal audio output.
A full E-AC-3 decoder with a higher rank takes precedence. Ordinary E-AC-3
and unsupported frame layouts require a compatible decoder.

The application handles transport, permissions and demuxing. Browsers with
private codec lists or isolated runtimes may lack this path. Players using
mpv's gpu-next can process decoded Dolby Vision metadata automatically
when their video decoder preserves it.

## Local playback options

Open **Dolby Vision and Dolby Atmos** in Uke Control. Select a local,
unencrypted file to check it. Output choices apply to the current playback.
The display and audio route stay under the desktop's control.

To inspect a file or start playback from a terminal, run

    ukectl media inspect movie.mkv
    ukectl media play movie.mkv auto stereo
    ukectl media play movie.mkv sdr off
    ukectl media play track.ec3 off headphones

The inspection returns JSON. The first option after the filename selects
automatic display output, BT.709 SDR or no Vision processing. The second
selects stereo playback, binaural rendering for headphones or the player's
normal audio path. Choose at least one supported mode.

Video requires Dolby Vision metadata in the decoded sample of the first
video track. The player uses gpu-next and the display capabilities reported
by the desktop. AV1 and HEVC depend on installed decoders. The initial scan
covers up to twelve video packets. Dual-layer enhancement reconstruction,
DRM streams and certified panel output are outside this interface.

For audio, Uke checks up to four E-AC-3 tracks and selects the first with
decodable JOC object metadata in the first eight frames. It accepts an
independent 48 kHz six-block stream. OpenJOC renders two channels through
the current output. The audio pipe supports uninterrupted forward playback.
Restart to play from the beginning. TrueHD Atmos and AC-4 are unsupported.
Processing leaves the speaker protection and gain settings unchanged.

## Packaging

The 3.77.0 streaming decoder extends the cumulative 3.76.1 recipe.
Use the parent spec and its staged SOURCES directory, including the
pinned local media archive. Write the generated spec to a new path.

    stream/prepare.sh PARENT_SPEC SOURCES NEW_SPEC

The producing build checks automatic selection and direct decoding on
the same stream and compares their PCM output. It also tests invalid
frames, timing and the installed library dependencies. The fixtures
use public OpenJOC access units and require no speaker hardware.
