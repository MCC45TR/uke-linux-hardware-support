# Face unlock

Uke Control enrolls a local account through PolicyKit. In Plasma, open **System
and updates → Face unlock** and enroll, then select **Face** on the lock screen.
The original password authenticator remains available in Plasma. Removing the
enrollment deletes the local template immediately. Resetting the password
invalidates the previous enrollment.

The software uses the fitted POCO Pad X1 front camera through Fedora libcamera.
Camera capture starts on enrollment or an explicit lock-screen request and stops
when the request finishes. Only face embeddings are stored, in a root-only
directory. Camera frames are processed in memory. The fitted RGB camera and
software presentation checks provide limited resistance to photos and videos.

The production core package carries YuNet (MIT) and SFace (Apache-2.0) from
OpenCV Zoo, the Apache-2.0 ONNX conversion of MiniFASNet-V2 from garciafido,
based on minivision-ai's Silent-Face-Anti-Spoofing, and Intel's Apache-2.0
[open-closed-eye-0001] model. The source manifest pins the model inputs and
the RPM build checks each model with Fedora OpenCV.

Guided enrollment shows a mirrored preview, a placement guide and progress
through three face captures and two movements. Briefly close both eyes and
open them again. Turn your head a little to the requested side, then look back
at the camera. The side is selected independently for each attempt. The camera
must keep tracking the same face through the movements. Face verification also
checks the stored template and passive presentation model. Existing templates
work with the movement prompts.

The authorized enrollment connection receives reduced-size previews from the
same acquisition used for detection. Uke Control Qt keeps one preview in memory
and clears it on cancel or completion. Plasma displays the movement instructions
through PAM messages. The lock-screen connection carries instructions and the
result. The enrollment preview uses the fitted front camera's 960 × 720,
30 fps stream and gives guidance for dim light and an unverified face. It
can display a new preview while waiting for the next face measurement.
The package exposes this protocol as `uke-control(face-unlock-quality-v1)`.

[open-closed-eye-0001]: https://github.com/openvinotoolkit/open_model_zoo/tree/2023.3.0/models/public/open-closed-eye-0001
