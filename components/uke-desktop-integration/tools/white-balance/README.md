# O82 White Balance

On Uke with Plasma Wayland, place a neutral white card next to the large white
sample and hold screen brightness and ambient light steady. Adjust the three
channels while checking the gray strip too. Save the result as an ICC file and
use **Apply saved ICC** to select it for the internal DSI screen. The window
closes before KWin uses the correction. Reopen the application and select
**Return to sRGB** to remove the active ICC selection.

Use the base profile selector to adjust an existing fitted factory sRGB D65
or P3 D65 preview. The preview is generated in the session runtime directory
and selected by KWin. It appends one VCGT correction after the source ICC
transform. The patch itself stays unmodified in factory mode to avoid
applying the correction twice. Closing the test restores the original color
source and power preference. Apply a saved ICC to keep the new white balance.

The sliders attenuate the channels between 128 and 255. The live patch and the
ICC use the same per-channel gain in linear light. The profile uses a nominal
sRGB display description and the standard VCGT curves read by KWin. It describes
a visual white balance under the observed light. A colorimeter is required to
characterize gamut, luminance and D65 colorimetry. User profiles are written
with owner-only permissions. The application requires an O82 panel with the
private kernel preset idle and uses the existing KScreen output interface.

Choose **Adapt to room light** in the tool or its launcher menu. Select the
saved calibration ICC and start under the light used to match the white
card. The first reliable front-sensor reading sets the reference for the
current run. The tool makes a gradual, bounded adjustment to the white
balance as the room gets warmer or cooler. It leaves the saved ICC untouched.

The window can be minimized. Stop or close it to restore the previous color
selection. Adaptation requires Night Light to be off. Sampling pauses while
the screen is locked. If reliable samples expire, the calibration ICC supplies
the reference white until a reliable reading returns.
