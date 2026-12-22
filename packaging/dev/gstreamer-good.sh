#!/usr/bin/bash
set -euo pipefail
mkdir result
curl -fsSL --max-time 240 --retry 3 --max-filesize 24000000 https://kojipkgs.fedoraproject.org/packages/gstreamer1-plugins-good/1.28.10/1.fc46/data/signed/91211fce/src/gstreamer1-plugins-good-1.28.10-1.fc46.src.rpm -o input.rpm
echo '8971252bd770d4bb1f51494c695ab4ef9b8e8065a4b2dc2dde360b395bc6d6ee  input.rpm'|sha256sum -c -
rpm2cpio input.rpm | (cd result && cpio --quiet -idm --no-preserve-owner)
cd result
url=https://raw.githubusercontent.com/MCC45TR/uke-linux-hardware-support/7e50dc2575993f24f02413bbc78c6e93e2904a5a/packaging/families/gstreamer-qcom
cat >files <<'FILES'
7079e9b36c45607cc883f6ad1dd2ba0368d6e241bc26d2db8c2888775933bb3c  0001-v4l2-map-qcom-compressed-formats.patch
f11c5639dcabb14923fbf02c2cd32d765f47d1ea5a25b57aad50a2b564bf9085  0002-v4l2-negotiate-qcom-compressed-dmabufs.patch
a8298f06ada3840004fa3d400a386f432fc477c064fafdedf647cfde2afae462  0003-v4l2-probe-hevc-input-with-coded-format.patch
72cd4cace9fd36f22a39f84528bd77dc1a510b6df9922dddfae9792261bcdc82  0004-v4l2-clamp-p030-at-visible-width.patch
c8b528e834880bf0a4e7e151d32d6a741d0e5cb38dca3028a8abd9a9db48a856  qcom-ubwc-layout-test.c
0a47edbc122019a9057db0172ea371b195aab92d023a9a5b2359cf74655a090d  v4l2-coded-format-test.c
FILES
while read -r hash file; do
    curl -fsSL --retry 3 --max-time 60 --max-filesize 100000 "$url/$file" -o "$file"
done <files
sha256sum -c files
unlink files
patch --fuzz=0 --batch --forward gstreamer1-plugins-good.spec <<'PATCH'
--- stock
+++ desired
@@ -36,5 +36,5 @@
 Name:           gstreamer1-plugins-good
 Version:        1.28.10
-Release:        1%{?dist}
+Release:        1%{?dist}.1.uke
 Summary:        GStreamer plugins with good code and licensing

@@ -55,4 +55,12 @@
 # See http://www.freedesktop.org/software/appstream/docs/ for more details.
 Source1:        gstreamer-good.appdata.xml
+Source2:        qcom-ubwc-layout-test.c
+Source3:        v4l2-coded-format-test.c
+
+# Upstream GStreamer merge request 8195 and the published Qualcomm layout.
+Patch0:         0001-v4l2-map-qcom-compressed-formats.patch
+Patch1:         0002-v4l2-negotiate-qcom-compressed-dmabufs.patch
+Patch2:         0003-v4l2-probe-hevc-input-with-coded-format.patch
+Patch3:         0004-v4l2-clamp-p030-at-visible-width.patch

 BuildRequires:  meson >= 0.48.0
@@ -217,5 +225,5 @@

 %prep
-%setup -q -n gst-plugins-good-%{version}
+%autosetup -p1 -n gst-plugins-good-%{version}

 %build
@@ -375,4 +383,15 @@


+%check
+%{__cc} %{optflags} -std=c11 -Wall -Wextra -Werror -I sys/v4l2 \
+    %{SOURCE2} -o qcom-ubwc-layout-test
+./qcom-ubwc-layout-test
+awk '/^gst_v4l2_object_select_coded_format \(/ { print "gboolean"; emit = 1 }
+     emit { print }
+     emit && /^}/ { exit }' sys/v4l2/gstv4l2object.c > v4l2-coded-format-implementation.h
+%{__cc} %{optflags} -std=c11 -Wall -Wextra -Werror -I . \
+    %{SOURCE3} -o v4l2-coded-format-test
+./v4l2-coded-format-test
+
 %changelog
 * Fri Dec 11 2026 Gwyn Ciesla <gwync@protonmail.com> - 1.28.10-1
PATCH
