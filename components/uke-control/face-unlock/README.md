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
OpenCV Zoo, and the Apache-2.0 ONNX conversion of MiniFASNet-V2 from
garciafido, based on minivision-ai's Silent-Face-Anti-Spoofing. The source
manifest pins the model inputs and the RPM build checks that each model loads
and executes with Fedora OpenCV.

Guided enrollment shows a mirrored preview, a placement guide and the accepted
capture count. The authorized enrollment connection receives reduced-size
previews from the same acquisition used for detection. The Qt interface keeps
one preview in memory and clears it on cancel or completion. The lock-screen
PAM request continues to use the non-streaming verification protocol.

The preview protocol is exposed as `uke-control(face-unlock-guided-v1)`.
