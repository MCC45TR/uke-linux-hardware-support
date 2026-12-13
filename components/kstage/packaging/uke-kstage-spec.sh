#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Render the Uke COPR spec for the same kstage-VERSION.tar.gz as MCC Support.
set -euo pipefail
cd "$(dirname "$0")"
sed -e 's/^Name: *kstage$/Name:           uke-kstage/' \
    -e 's/^Source0: *%{name}-/Source0:        kstage-/' \
    -e 's/^%autosetup$/%autosetup -n kstage-%{version}/' \
    -e '/^Obsoletes: *uke-stage /a\
Provides:       kstage = %{version}-%{release}\
Provides:       kstage%{?_isa} = %{version}-%{release}\
Obsoletes:      kstage < 2.5.1' \
    -e '/^- Rename Uke Stage to KStage/a\
- Use uke-kstage in Uke repositories and replace the initial kstage package.' \
    kstage.spec
