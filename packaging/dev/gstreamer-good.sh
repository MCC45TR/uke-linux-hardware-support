#!/usr/bin/bash
# Replay the last verified Dev source. The PC composes new releases from Fedora.
set -euo pipefail
export LC_ALL=C
p=gstreamer1-plugins-good
v=1.28.10-1.fc46.7.uke
url=https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-linux-dev/srpm-builds/11602314
curl -q --proto '=https' --proto-redir '=https' -fsSL --max-time 180 --retry 2 --max-filesize 32000000 "$url/$p-$v.src.rpm" -o input.rpm
echo '94d1ad895494e9b64c9cebc4e74b9c19d80ca359e4d177bf01f52e0f1eddd16b  input.rpm' | sha256sum -c --strict -
rpmkeys --checksig --nosignature input.rpm
[[ $(rpm -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}-%{SOURCEPACKAGE}' input.rpm) == "$p-$v-1" ]]
mkdir result
rpm2cpio input.rpm | (cd result && cpio -idm --quiet --no-preserve-owner --no-absolute-filenames)
test -f "result/$p.spec"
test -f "result/gst-plugins-good-1.28.10.tar.xz"
test -f result/iris-qc10c-test.c
test "$(grep -Ec '^Patch[0-9]+:' "result/$p.spec")" = 7
test "$(grep -c '^%check$' "result/$p.spec")" = 1
