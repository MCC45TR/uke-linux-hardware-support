# Face unlock

Uke Control enrolls a local account through PolicyKit. In Plasma, open **System
and updates → Face unlock** and enroll, then select **Face** on the lock screen.
The original password authenticator remains available in Plasma. Removing the
enrollment deletes the local template immediately. Resetting the password
invalidates the previous enrollment.

The software uses the fitted POCO Pad X1 front camera through Fedora libcamera.
The service selects CPU debayering for its own camera stream. Other applications
retain their normal image processing settings.

In low light the service meters the centre of the image before face detection.
It can request up to one stop of extra exposure in half-stop increments and
brighten shadows in the localization image and preview. Face matching and
presentation checks use the original camera crops with a single bounded tone
adjustment. No frame blending is used. Exposure compensation ends with the
face capture. In very dark rooms, add a light in front of your face.

Camera capture starts on enrollment or an explicit lock-screen request and stops
when the request finishes. Only face embeddings are stored, in a root-only
directory. Camera frames are processed in memory. The fitted RGB camera and
software presentation checks provide limited resistance to photos and videos.

The production core package carries YuNet (MIT) and SFace (Apache-2.0) from
OpenCV Zoo, the Apache-2.0 ONNX conversion of MiniFASNet-V2 from garciafido,
based on minivision-ai's Silent-Face-Anti-Spoofing, and the Apache-2.0
[Face Mesh] ONNX export by Yakhyo of Google's MediaPipe face landmarks
via PINTO0309. The source manifest pins the model inputs and
the RPM build checks each model with Fedora OpenCV.

**Require movement** is on by default, including for previous enrollments.
Turn it off in Face unlock to use just your face during enrollment and unlock.
For an existing enrollment, authenticate to apply the change without replacing
your template. Without movement prompts the camera may be easier to fool with
a photo or video. Keep movement on for additional protection.

Both modes require three separate, consistent face captures with passive
presentation checks. Each unlock capture must also match at least two stored
samples. With movement enabled, guided enrollment shows a mirrored preview, a placement guide and progress
through three face captures and two movements. Briefly close both eyes and
open them again. Turn your head a little to the requested side, then look back
at the camera. The side is selected independently for each enrollment attempt.
On the Plasma lock screen, look at the camera, then briefly close both eyes
and reopen them when prompted. Verification checks the stored template and
passive presentation model before and after the blink. Existing templates
work with this unlock flow.

The authorized enrollment connection receives reduced-size previews from the
same acquisition used for detection. Uke Control Qt keeps one preview in memory
and clears it on cancel or completion. Plasma displays the movement instructions
through PAM messages. The lock-screen connection carries instructions and the
result. Enrollment and verification use the front camera's 3280 × 2460
sensor mode and the full 3272 × 2460 RGBx image available from the software
ISP. A 640 × 480 copy locates the face. Identity and presentation checks use
the original pixels. Keep both eyes, your nose and your mouth in view.
During setup, brief interruptions preserve completed captures within the same
attempt. Each new capture must match every previous one. Multiple faces reset
the sequence. Lock-screen checks still require fresh, consecutive matches.
Face-only mode checks visible landmarks without requiring a blink baseline.
The package exposes the movement preference as `uke-control(face-unlock-options-v1)`.

A second detection scale covers faces close to the camera. For backlit
faces, the service lifts shadows in the model inputs. Movement mode measures
both eyelids relative to their initial opening. Blink naturally and reopen
both eyes. A wink does not satisfy the movement check. Face-only mode skips
the landmark model. No eyelid measurements are stored.

[Face Mesh]: https://github.com/yakhyo/mediapipe-face-mesh-onnx

## Encrypted enrollments

The Uke face service requires a kernel with `/dev/uke-face-vault`. The kernel
derives an AES-256-GCM key from a fresh UFS hardware-wrapped key for each
write. It authenticates the format, account ID, wrapped key and nonce.
The encrypted record contains the face samples, movement preference and
password binding. A hardware or authentication failure leaves password login
available. Removing an enrollment also works without the vault.

An administrator can run `/usr/libexec/uke-control/face-unlock check-vault`
to exercise the hardware with synthetic data. To import a trusted existing
enrollment, run `/usr/libexec/uke-control/face-unlock migrate-vault UID`
as root, substituting the account's numeric UID. The service authenticates
and compares the replacement before renaming it. If the previous file may
have been modified, remove it and enroll again through Uke Control. Normal
unlock never accepts an unencrypted file.

Protection covers a copied record. Matching still runs in Linux memory.
Privileged code on the same tablet can use the vault. This interface provides
no boot-state binding, rollback counter or erasure guarantee for old copies.

## Lock-screen performance

On a lock-screen request the worker prepares the models during camera startup.
The current SensorProxy orientation selects the first view to search. All four
views remain available. ARM64 uses a vectorized 4×4 area average for the
localization image. The package checks this step against OpenCV. Identity
and passive presentation checks can run concurrently on the same frame.
A missing or failed required check cannot authorize an unlock.

Run `/usr/libexec/uke-control/face-unlock benchmark /usr/share/uke-control/face-unlock`
to measure the local CPU and optional OpenCL reduction using synthetic data.
This command does not open the camera or read an enrollment. OpenCL is used
only in this diagnostic. For temporary worker timings an administrator may
create an empty root-owned file at `/run/uke-face-unlock/timing` with mode 0600.
The worker logs stage times in milliseconds for up to 15 minutes from the
file's modification time. Remove the file to stop collecting new timings.

## Low-light assistance

The worker meters a visible face while retaining scene-wide highlight limits.
When the normal search misses a dark scene, the detector can search a
noise-filtered image with local contrast enhancement. This cannot retry a
rejected identity or presentation check. The original crops, thresholds,
multi-face rejection and movement policy still apply.

A Plasma greeter with screen light enabled listens at
`/run/user/<uid>/uke-fill-<greeter-pid>.sock` during the lock session.
Only the guided PAM worker may negotiate request version 2. Its side channel
is output-only. At most four UKFL packets can carry a single level each
(0 off, 1 soft, 2 stronger). Only the level byte reaches the greeter.
A missing listener uses version 1 as before. The stream closes on completion,
cancellation or worker exit. No authentication data travels over this channel.
