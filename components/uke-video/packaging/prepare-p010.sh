#!/usr/bin/bash
# SPDX-License-Identifier: MIT
# Reconstruct the retained VA source without invoking its historical spec.
set -Eeuo pipefail
source_rpm=$(realpath "${1:?video integration SRPM required}")
delta=$(realpath "${2:?UHD patch required}")
header=$(realpath "${3:?transfer header required}")
echo "0a12b1c4e8e4b5ac59a3dfd8ba9f092569bfa297fffb3c14b002d01b9fdaa485  $source_rpm" | sha256sum -c --strict
mkdir video-source
cd video-source
rpm2cpio "$source_rpm" | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner
tar -xJf uke-video-integration-1.0.0.tar.xz
inputs=$PWD/uke-video-integration-1.0.0/inputs/uke-vaapi-v4l2
archive=$inputs/libva-v4l2-6d03c3f8fb19b86f84b2b6c60ff20d1402f0ac41.tar.gz
echo "e8756bf642eb3fc458209b8dd2380571dcb52ec4b2201e9d09db208b7e995d52  $archive" | sha256sum -c --strict
mkdir driver
tar -xzf "$archive" --strip-components=1 -C driver
patches=("$inputs"/000[1-7]-*.patch "$PWD/0008-encoder-cpu-copy-default.patch")
test "${#patches[@]}" = 8
cd driver
for input in "${patches[@]}" "$delta"; do
    patch -p1 --batch --forward --fuzz=0 --no-backup-if-mismatch < "$input"
done
install -m644 "$inputs"/uke-video-{activity.cpp,activity.hpp,protocol.hpp} src/
install -m644 "$header" src/p010-transfer.hpp
