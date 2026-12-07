# SPDX-License-Identifier: MIT
# Extend a current, frozen Uke Control release recipe without editing its
# inherited source, package ownership or build checks.
function once(key) {
    if (++seen[key] != 1) {
        print "Unexpected duplicate in parent spec: " key > "/dev/stderr"
        exit 1
    }
}
function emit(key, line) {
    once(key)
    print line
}
/^%global uke_control_version / {
    emit("version", "%global uke_control_version " version)
    next
}
/^Source9911:/ {
    print "Parent source number collides with face unlock" > "/dev/stderr"
    exit 1
}
/^%description[[:space:]]*$/ {
    emit("sources", "Source9911: uke-control-face-unlock.tar.xz\n" \
        "BuildRequires: pkgconfig(gstreamer-app-1.0) pkgconfig(gstreamer-video-1.0)\n" \
        "BuildRequires: pkgconfig(opencv4) pkgconfig(pam)\n" \
        "Requires: libcamera-gstreamer\n" \
        "Provides: uke-control(face-unlock-v1) = 1\n")
}
/^%prep[[:space:]]*$/ {
    print
    emit("prep", "mkdir -p %{_builddir}/uke-face-unlock\n" \
        "printf '%%s  %%s\\n' " source_sha " '%{SOURCE9911}' | sha256sum -c --strict\n" \
        "tar -xJf '%{SOURCE9911}' -C %{_builddir}/uke-face-unlock\n" \
        "(cd %{_builddir}/uke-face-unlock && sha256sum -c --strict models/SHA256SUMS)")
    next
}
/^%build[[:space:]]*$/ {
    print
    emit("build", "make -C %{_builddir}/uke-face-unlock %{?_smp_mflags} " \
        "CXXFLAGS='%{optflags} -std=c++20 -Wall -Wextra -Wpedantic -Werror' " \
        "LDFLAGS='%{build_ldflags}'")
    next
}
/^%install[[:space:]]*$/ {
    print
    emit("install", \
        "face=%{_builddir}/uke-face-unlock\n" \
        "install -Dpm755 \"$face/face-unlock\" %{buildroot}%{_libexecdir}/uke-control/face-unlock\n" \
        "install -Dpm755 \"$face/pam_uke_face_unlock.so\" %{buildroot}%{_pam_moduledir}/pam_uke_face_unlock.so\n" \
        "install -Dpm644 \"$face/packaging/kde-face\" %{buildroot}%{_prefix}/lib/pam.d/kde-face\n" \
        "install -Dpm644 \"$face/packaging/uke-face-unlock.socket\" %{buildroot}%{_unitdir}/uke-face-unlock.socket\n" \
        "install -Dpm644 \"$face/packaging/uke-face-unlock@.service\" %{buildroot}%{_unitdir}/uke-face-unlock@.service\n" \
        "install -Dpm644 \"$face/packaging/80-uke-face-unlock.preset\" %{buildroot}%{_unitdir}-preset/80-uke-face-unlock.preset\n" \
        "install -Dpm644 \"$face/packaging/uke-face-unlock.conf\" %{buildroot}%{_tmpfilesdir}/uke-face-unlock.conf\n" \
        "install -Dpm644 \"$face/packaging/org.senemos.uke.face-unlock.policy\" %{buildroot}%{_datadir}/polkit-1/actions/org.senemos.uke.face-unlock.policy\n" \
        "install -dm0700 %{buildroot}%{_sharedstatedir}/uke-face-unlock\n" \
        "install -d %{buildroot}%{_datadir}/uke-control/face-unlock %{buildroot}%{_licensedir}/uke-control/face-unlock\n" \
        "install -pm644 \"$face\"/models/*.onnx %{buildroot}%{_datadir}/uke-control/face-unlock/\n" \
        "install -pm644 \"$face\"/packaging/*-LICENSE %{buildroot}%{_licensedir}/uke-control/face-unlock/\n" \
        "install -Dpm644 \"$face/README.md\" %{buildroot}%{_docdir}/uke-control/FACE-UNLOCK.md")
    next
}
/^%check[[:space:]]*$/ {
    print
    emit("check", \
        "%{buildroot}%{_libexecdir}/uke-control/face-unlock check-models %{buildroot}%{_datadir}/uke-control/face-unlock\n" \
        "nm -D --defined-only %{buildroot}%{_pam_moduledir}/pam_uke_face_unlock.so | grep -w pam_sm_authenticate")
    next
}
/^%post -n uke-control[[:space:]]*$/ {
    print
    emit("post", "%systemd_post uke-face-unlock.socket\n%tmpfiles_create uke-face-unlock.conf")
    next
}
/^%posttrans -n uke-control[[:space:]]*$/ {
    print
    emit("posttrans", \
        "face_preset=%{_sharedstatedir}/uke-face-unlock/.socket-preset-v1\n" \
        "if ! test -e \"$face_preset\" && systemctl preset uke-face-unlock.socket; then\n" \
        "    install -m0600 /dev/null \"$face_preset\" || :\n" \
        "fi\n" \
        "if test -d /run/systemd/system && systemctl is-enabled --quiet uke-face-unlock.socket; then\n" \
        "    systemctl start uke-face-unlock.socket || :\n" \
        "fi")
    next
}
/^%preun -n uke-control[[:space:]]*$/ {
    print
    emit("preun", "%systemd_preun uke-face-unlock.socket")
    next
}
/^%postun -n uke-control[[:space:]]*$/ {
    print
    emit("postun", "%systemd_postun uke-face-unlock.socket")
    next
}
/^%files -f .*media-runtime\/rpm-files$/ {
    print
    emit("files", \
        "%{_libexecdir}/uke-control/face-unlock\n" \
        "%{_pam_moduledir}/pam_uke_face_unlock.so\n" \
        "%{_prefix}/lib/pam.d/kde-face\n" \
        "%{_unitdir}/uke-face-unlock.socket\n" \
        "%{_unitdir}/uke-face-unlock@.service\n" \
        "%{_unitdir}-preset/80-uke-face-unlock.preset\n" \
        "%{_tmpfilesdir}/uke-face-unlock.conf\n" \
        "%{_datadir}/polkit-1/actions/org.senemos.uke.face-unlock.policy\n" \
        "%attr(0700,root,root) %dir %{_sharedstatedir}/uke-face-unlock\n" \
        "%{_datadir}/uke-control/face-unlock\n" \
        "%license %{_licensedir}/uke-control/face-unlock\n" \
        "%doc %{_docdir}/uke-control/FACE-UNLOCK.md")
    next
}
/^%changelog[[:space:]]*$/ {
    print
    emit("changelog", "* " date " Uke Linux Maintainers - " version "-1\n- Add local face verification for the Plasma lock screen.\n")
    next
}
{ print }
END {
    if (length(seen) != 12 || source_sha !~ /^[0-9a-f]+$/ || length(source_sha) != 64 ||
        version !~ /^[0-9]+\.[0-9]+\.[0-9]+$/ || !date)
        exit 1
}
