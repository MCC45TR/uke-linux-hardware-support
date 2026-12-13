# SPDX-License-Identifier: MIT
/^%global uke_control_version / { $3 = "3.76.0" }
/^License: / { $0 = $0 " AND Unicode-3.0 AND Zlib" }
/^Source9914:/ {
    print "Source9915: " archive
    print "Provides: uke-control(local-media-v1) = 1"
    print "Requires: /usr/bin/mpv /usr/bin/ffmpeg /usr/bin/ffprobe /usr/bin/timeout"
    source++
}
/^%build$/ {
    print "("
    print "cd %{_builddir}/ukectl"
    print "echo " digest " \"%{SOURCE9915}\" | sha256sum -c --strict"
    print "tar -xJf \"%{SOURCE9915}\""
    print "echo a069b1a61168062baadb36136a90819df6156efaf0ffed5dec3be0a4cca57764 src/speaker_preflight.rs | sha256sum -c --strict"
    print "install -m644 immersive/speaker_preflight.rs src/speaker_preflight.rs"
    print "sed -i '/^\\[dependencies\\]$/a uke-immersive = { path = \"immersive\" }' Cargo.toml"
    print "sed -i '/^fn run(words: Vec<OsString>)/r immersive/dispatch' src/bin/ukectl-cli/main.rs"
    print "sed -i '/^const GROUPS: /r immersive/help' src/help.rs"
    print "grep -Fq 'uke_immersive::command' src/bin/ukectl-cli/main.rs"
    print "grep -Fq 'media inspect FILE' src/help.rs"
    print "grep -Fq 'uke-immersive =' Cargo.toml"
    print ")"
    build++
}
/^%install$/ {
    print
    print "mkdir -p %{buildroot}%{_licensedir}/%{name}/local-media"
    print "cp -r %{_builddir}/ukectl/immersive/licenses/. %{buildroot}%{_licensedir}/%{name}/local-media/"
    install++
    next
}
/^%check$/ {
    print
    print "(cd %{_builddir}/ukectl && cargo test --offline --locked --target-dir target --manifest-path immersive/Cargo.toml --lib)"
    print "LD_LIBRARY_PATH=\"%{buildroot}%{_libdir}\" %{buildroot}/usr/bin/ukectl media --help | grep -F 'media inspect FILE'"
    check++
    next
}
/^%files / {
    print
    print "%license %{_licensedir}/%{name}/local-media"
    files++
    next
}
/^%changelog$/ {
    print
    print "* Sat Dec 12 2026 Uke Linux Maintainers - 3.76.0-1"
    print "- Inspect and play local Dolby Vision and E-AC-3 JOC media."
    print "- Expose the last protected coil comparisons in speaker preflight."
    print ""
    logentry++
    next
}
{ print }
END { if(source!=1 || build!=1 || check!=1 || install!=1 || files!=1 || logentry!=1) exit 1 }
