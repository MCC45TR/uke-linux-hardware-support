# SPDX-License-Identifier: MIT
/^%global uke_control_version / { $3 = "3.78.0" }
/^Source9916: / {
    print "Source9917: " archive
    print "Provides: uke-control(notification-light-v1) = 1"
    print "BuildRequires: /usr/bin/busctl /usr/bin/dbus-run-session"
    source++
}
/^%build$/ {
    print "("
    print "cd %{_builddir}/ukectl"
    print "echo " digest " \"%{SOURCE9917}\" | sha256sum -c --strict"
    print "echo 0a76b8504537409ca02a42ffc730eb2e7cdf78414310c10f7e27834628f01dfd src/bus.rs | sha256sum -c --strict"
    print "echo 59fd984bb2cdd63f486f989e8e5a854ad6cd7b4378e2d06a6213dfc4ec199fb3 src/led_broker.rs | sha256sum -c --strict"
    print "echo ac654fab69eac9342fa055505752db29d4ff8f194b2d2ac165b62314715fc7fd src/service_event.rs | sha256sum -c --strict"
    print "mkdir notification-light"
    print "tar -xJf \"%{SOURCE9917}\" -C notification-light"
    print "install -m644 notification-light/*.rs src/"
    print "sed -i '/^pub mod led_broker;$/a #[cfg(feature = \"backend\")]\\nmod led_pattern;\\n#[cfg(feature = \"backend\")]\\npub mod led_notifications;' src/lib.rs"
    print "sed -i '/^fn run(words: Vec<OsString>)/r notification-light/dispatch' src/bin/ukectl-cli/main.rs"
    print "sed -i 's/led status\\\\nled auto/led status\\\\nled notifications --help\\\\nled auto/' src/help.rs"
    print "sed -i 's/^version = \"3.77.0\"$/version = \"3.78.0\"/' immersive/Cargo.toml immersive/Cargo.lock immersive/stream/Cargo.toml"
    print "grep -Fq 'led notifications --help' src/help.rs"
    print "grep -Fq 'pub mod led_notifications;' src/lib.rs"
    print ")"
    build++
}
/^%install$/ {
    print
    print "install -Dm644 %{_builddir}/ukectl/notification-light/uke-control-notification-light.service %{buildroot}%{_userunitdir}/uke-control-notification-light.service"
    print "mkdir -p %{buildroot}%{_userunitdir}/graphical-session.target.wants"
    print "ln -s ../uke-control-notification-light.service %{buildroot}%{_userunitdir}/graphical-session.target.wants/"
    install++
    next
}
/^%check$/ {
    print
    print "("
    print "cd %{_builddir}/ukectl"
    print "cargo test --offline --release --lib led_"
    print "timeout 30 dbus-run-session -- cargo test --offline --release --lib notification_session -- --ignored"
    print "XDG_CONFIG_HOME=$PWD/notification-light/empty LD_LIBRARY_PATH=%{buildroot}%{_libdir} %{buildroot}/usr/bin/ukectl led notifications status | jq -e '.enabled == false and .color == \"accent\"'"
    print ")"
    check++
    next
}
/^%files / {
    print
    print "%{_userunitdir}/uke-control-notification-light.service"
    print "%{_userunitdir}/graphical-session.target.wants/uke-control-notification-light.service"
    files++
    next
}
/^%changelog$/ {
    print
    print "* Sat Dec 12 2026 Uke Linux Maintainers - 3.78.0-1"
    print "- Add optional desktop notification patterns to the RGB broker and ukectl."
    print ""
    logentry++
    next
}
{ print }
END { if(source!=1 || build!=1 || check!=1 || install!=1 || files!=1 || logentry!=1) exit 1 }
