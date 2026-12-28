# Uke Plasma Camera

With Flash On and automatic focus assistance enabled, rear touch focus can wait for fresh dark frames. The assist pulse remains limited to 240 ms at minimum intensity.

The live preview releases the camera when you lock the screen, minimize the
window or hide it. Unlock and show the window to resume with the selected
lens. This cancels a pending shutter countdown. A photo already being taken
can finish, and a video recording continues until you stop it.

When Gallery covers the preview, Camera stops drawing frames and tracking
orientation. With default controls it also releases the lens until you
close Gallery. A custom zoom or focus lock keeps the lens active so you
can return to the same framing.

The DCIM setting saves photos in `~/DCIM` regardless of where you launch
Camera. Shots with matching names get separate files. The camera writes
the capture time before the finished photo appears in Gallery.

For detailed device and orientation messages, start Camera with
`QT_LOGGING_RULES='uke.camera.preview.debug=true' plasma-camera`.

Settings → Camera → Shutter sound controls the sound played after a photo is saved. It is on by default and follows system audio settings.

Fedora RPM packaging for Uke's Plasma Camera patches. The build starts from the
Plasma Camera 26.11.90 archive used by Fedora Rawhide
(`0b4b8cad855001b781a5a47717182bc7020cb526`) and verifies its SHA-512 before
applying patches in RPM order. The original Fedora libcamera, Qt and KDE
libraries are runtime dependencies.

The patches follow the screen direction in the viewfinder and still captures,
label built-in cameras by location, and support tapping a point on the
viewfinder to focus it. The POCO Pad X1 rear camera also supports
tap-to-focus with Fedora's simple libcamera pipeline. The app measures
contrast near the point using the kernel's V4L2 lens control. It locks the
lens after determining focus. Tap another point to change the target,
including while the camera is still focusing. The front camera has fixed focus.

The POCO Pad X1 rear viewfinder checks for underexposure at startup with
flash off and automatic settings. In dim light it briefly adjusts sensor
gain while leaving shutter speed and white balance on automatic.

With the app closed, aim at a stationary target and run
`plasma-camera --rear-startup-check` to sample nine seconds of preview
levels and camera metadata. Add `--baseline` to skip the initial correction.
Both commands keep the flash off and print numbers without saving images.

The front camera defaults to **Normal**, a centered crop retaining about
75% of the width and height. **Wide angle** uses the full view. The selection
applies to preview, photos and video and is saved between sessions.

Enable **Selfie light** in front-camera Photo mode to show a momentary white
screen during the shot. The option uses the current display brightness.

The top and bottom bars, camera menus and settings use a frosted preview
when graphics acceleration is available. In portrait the bottom bar also
covers the shutter row. Turn off **Blur the preview behind controls** in
Settings for a flat background. Software rendering uses the same fallback.
These effects apply only to the interface.

Settings opens a panel at the right on wide screens or at the bottom on
narrow screens. Choose a row to see its options. Use Back to return to
the list or Close to resume shooting. Flash and other
quick menus slide down from the toolbar. Tap outside or pull up on the
handle to dismiss a menu. The frosted background uses a reduced-size
preview texture while the camera window is active.

Drag the strip to center Panorama, Video, Photo, Night or Document.
Swipe briefly for the adjacent mode or drag across several modes.
You can tap again while the strip moves. Both ends spring back.
You can also tap a mode or use the arrow keys. In landscape on tablets the shutter sits on the right, between the last capture and the
camera switch. In portrait these controls sit below the mode strip.

Tap **Pro** to show the adjustments supported by the active camera.
Use **•••** for presets, contrast, saturation, sensor modes and automatic reset.
Tap the format indicator to set the crop, JPEG quality or video profile.
**Framing** groups grid, level, preview fit, exposure lock and scanning.
Switch between these panels directly from the toolbar. Toggle **Mirror
selfies** to change the front camera preview and output together.
**Pro mode** offers automatic exposure and shutter presets for motion, 50 Hz
and 60 Hz indoor lighting, and low light. The available presets depend on
the camera's shutter range. The timed presets keep gain automatic. Manual
shutter, sensor gain, contrast and saturation are available on cameras
that support them. **JPEG quality** sets the image quality and defaults to 90.

On the POCO Pad X1 rear camera, select **Pro mode → White balance → Meter
18% gray card**. Set shutter, gain and white balance to Auto, turn flash
off and center the evenly lit card. Keep it still until the second sample.
The camera checks rear illuminance and any timely front color readings
for changes. It derives white balance and exposure from the card. The
shutter interval stays fixed. Reset the exposure preset and white balance
to Auto to return to automatic metering. No factory data is written.

Run `plasma-camera --rear-light-check` to read the separate rear light
channel and optional raw front color value without opening a camera.

On POCO Pad X1 the rear camera flash menu offers Auto, Off, On when taking
a photo, and Continuous light. Timed shots use the V4L2 flash controller and
save a frame whose capture interval fits within the strobe. Pinch on the
viewfinder on the rear camera, drag across the zoom strip or tap 1×, 2×,
3× or 4× for animated digital zoom. Hold or drag to expand a horizontal
ruler under a fixed marker. Release to keep the exact zoom and collapse
the ruler. Tap the current preset again to adjust zoom with the slider. Saved photos
use the selected crop, and video keeps the resolution selected at start.

In **Panorama**, choose an initial sweep direction or let the first
movement determine it. Use **Document** to scan color or grayscale pages.
With edge detection enabled, tap the automatic capture button to capture
one steady page for review. Tap it again to cancel. The app detects the page, lets you adjust
each corner, and corrects perspective before adding the page. **Save PDF**
writes the accumulated pages into one file.

Use **Framing → Scan with camera** in Photo mode. The camera reads the code locally
and shows its contents. Copy the result or open an HTTP or HTTPS link.

Use **Framing → Fit preview to window** to keep the entire frame visible.
Turn it off to fill the window. This only changes the viewfinder.

Tap the round thumbnail to open **Gallery** inside Camera. Swipe between
items or use the grid to browse Pictures, Movies and DCIM. Double-tap
a photo to zoom. Play a video, share the selected file or confirm moving
it to Trash. A scanned PDF opens in the system viewer on request.

In Video mode, use **Video format** to choose a resolution and frame rate
together. The available rates reflect the active stream and sensor modes.
**Show measured camera FPS** displays the rate of distinct camera frames
submitted to the encoder during recording.

**Sensor modes** shows the media bus formats and dimensions reported by
the camera's V4L2 subdevice. Run `plasma-camera --camera-modes` to read the
same data as JSON. Pass a libcamera camera ID to select a single sensor.
Frame intervals appear where the driver provides them. The active mode
can also show timing derived from its V4L2 pixel rate and blanking controls.
When the selected sensor provides a power-line frequency control, use
**Anti-flicker** in the same dialog to choose one of the modes it reports.

On POCO Pad X1, **Use the flicker sensor** checks the lighting at rear camera
startup and on substantial brightness changes with flash off. The setting
is enabled by default. The app keeps the current exposure period when the
light measurements disagree. The 60 Hz control also covers 360 Hz lighting
because the 8.33 ms period includes three cycles. The displayed setting
selects an exposure period and does not identify the electrical supply.
Choosing a menu value manually takes priority until you re-enable the sensor.

The package shares the Plasma Camera launcher, settings and application ID.
Switch packages with `sudo dnf swap plasma-camera uke-plasma-camera` and return
to Fedora's version with `sudo dnf swap uke-plasma-camera plasma-camera`.
The Uke package uses its own three-part application version.

Run `make -f .copr/Makefile srpm outdir=/path/to/output` in this directory to prepare a source RPM. The camera patches use the upstream order in the spec file.

### Meeting camera stabilization

Use `/usr/libexec/uke-meeting-camera --check-eis-profile FILE` to validate a
private managed profile without opening the camera or the motion sensor.
The installed user service reads `senemos/uke-meeting-camera-profile.json`
under the user's configuration directory. The package ships no calibration.

For OV08D10 at 3264×1836 with a 1920×1080 crop at (672,378), a calibrated
416 Hz profile must match the O82 front EIS tuning record, gyro fit and
requested frequency. Older profiles retain 104 Hz. The broker acquires the
sensor only during an active, authorized stream with EIS selected, and
restores its previous settings on release. The profile check cannot measure
physical alignment, sample timing or image quality.

## Automatic still photos

With automatic exposure, unlocked brightness and the flash off, both built-in
cameras allow a short interval for exposure and available white balance
readings to settle. The camera skips up to five frames and stops waiting at
the first frame after 250 ms. It reduces noise in flat areas and limits
sharpening at edges when saving stills. HDR considers colour changes during
motion detection. Night mode discards frames when the scene changes.

The [colour profile tools](tools/quality/README.md) run on the development PC.

### Rear photo lighting

For standard photos with automatic exposure and flash off, open **Sensor
modes**, turn hardware anti-flicker off and select **Automatically reduce
bands in photos**. The camera looks for moving bands consistent with 100 or
120 Hz light across nine consecutive frames. It leaves the image alone when
motion, exposure or timing prevents a reliable estimate. Manual 50 and 60 Hz
modes take precedence. The switch applies to this camera session.

Select **On when taking a photo** and enable **Automatic focus light** in the
flash menu to allow a short white pulse during a tap-to-focus search
in the dark. Aim away from people and animals. Changing the flash mode or
leaving Photo mode clears the option. Auto flash never enables focus light.
Use **Flash intensity** to choose one of 20 photo levels. Focus assistance always uses the minimum. **Continuous light brightness** follows the kernel range and starts at the lowest level each time.

With the camera app closed, use `plasma-camera --rear-phase-check` on a
uniform matte target for aggregate RAW10 pattern statistics. A repeatable
pattern alone cannot establish phase autofocus or subject distance.
`plasma-camera --rear-focus-check` checks a standard photo and center focus
in memory. Adding `--flash-on` selects flash On and allows the same guarded
focus light, skipping the photo. Both checks release the camera without
saving frames.

### Phase-guided rear focus

On a supported full-resolution OV13B10 stream, tap a textured subject to
focus. The camera samples the paired RAW10 frame only during focus or an
explicit diagnostic. When both phase pairs agree and measurements at two
lens positions bracket focus, the app tests one position inside that
interval. A fresh contrast check determines whether to lock. Weak signals,
insufficient light or unavailable RAW leave the contrast search in control.

On a uniformly illuminated matte target, `plasma-camera --rear-phase-check`
waits for automatic exposure and reports paired frame coverage and mask
repeatability. On a textured target, `plasma-camera --rear-focus-check`
reports the number of phase estimates in `phaseSamples`, whether phase
guided a lens move in `phaseGuided`, and the final lock result in `locked`.
The checks keep images in memory.

### Window controls and photo review

The camera and gallery toolbars follow KDE’s window button order. The
maximize button toggles full screen, as do F11 and double-clicking an empty
area of the toolbar. Drag that area to move the window. On Plasma, you can
pin the window above or below others, show it on all desktops or hide it
from screen capture using the configured buttons or window menu.
The integrated frame uses Breeze’s rounded corner setting and the Kirigami
corner radius, including in full screen.
Turn off **Use in-app window controls** to use the system title bar.
Select the single-person or group icon to change
selfie framing. Tap the last capture to review it. Pull down an unzoomed
photo to return to the camera.

### Factory corrections and video motion

On the POCO Pad X1, automatic full-size sRGB stills can use a symmetric
luminance correction from the module shading mesh. Pro white balance
offers the fitted D50 gains. Raw calibration records remain private to
the device. The camera service checks rear module, focus and phase
records before supplying the derived rear profile. Phase focus still
requires image measurements and contrast confirmation.

With video stabilization enabled, the app requests the gyroscope during
recording. Sustained rotation lets the crop follow a pan sooner. Frame
matching supplies movement direction and works independently when motion
samples are unavailable. Pause or stop releases the sensor.
