# SPDX-License-Identifier: MIT
/^%global uke_control_version / { $3 = "3.77.0" }
/^Source9915: / {
    print "Source9916: " archive
    print "Provides: uke-control(stream-joc-v1) = 1"
    print "BuildRequires: pkgconfig(gstreamer-audio-1.0) /usr/bin/gst-launch-1.0 gstreamer1-plugins-base gstreamer1-plugins-good"
    print "Requires: gstreamer1-plugins-good"
    source++
}
/^%build$/ {
    print "("
    print "cd %{_builddir}/ukectl/immersive"
    print "echo " digest " \"%{SOURCE9916}\" | sha256sum -c --strict"
    print "mkdir stream"
    print "tar -xJf \"%{SOURCE9916}\" -C stream"
    print "sed -i 's/^version = \"3.76.0\"$/version = \"3.77.0\"/' Cargo.toml Cargo.lock"
    print ")"
    print
    next
}
/^install -m755 "%\{SOURCE154\}" "\$CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER"$/ {
    print
    linker++
    print "("
    print "cd %{_builddir}/ukectl/immersive/stream"
    print "cargo build --release --offline --target-dir target"
    print "\"$CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER\" %{build_cflags} -std=gnu11 -fPIC -shared -fvisibility=hidden -DUKE_VERSION='\"%{uke_control_version}\"' gstukejoc.c target/release/libuke_stream_audio.a $(pkg-config --cflags --libs gstreamer-audio-1.0) -ldl -lm -lpthread %{build_ldflags} -Wl,--exclude-libs,ALL -Wl,-z,defs -o libgstukejoc.so"
    print ")"
    build++
    next
}
/^%install$/ {
    print
    print "install -Dm755 %{_builddir}/ukectl/immersive/stream/libgstukejoc.so %{buildroot}%{_libdir}/gstreamer-1.0/libgstukejoc.so"
    install++
    next
}
/^%check$/ {
    print
    print "("
    print "cd %{_builddir}/ukectl/immersive/stream"
    print "cargo test --offline --release --locked --target-dir target --lib"
    print "export GST_PLUGIN_PATH_1_0=\"%{buildroot}%{_libdir}/gstreamer-1.0\" GST_REGISTRY_1_0=\"$PWD/gst-registry.bin\""
    print "gst-inspect-1.0 ukejocdec | grep -F libgstukejoc.so"
    print "fixture=../vendor/openjoc-api/tests/fixtures/timestamps.ec3"
    print "caps='audio/x-eac3,framed=(boolean)true,rate=(int)48000,channels=(int)6'"
    print "gst-inspect-1.0 --exists ac3parse"
    print "timeout 25 gst-launch-1.0 -v filesrc location=\"$fixture\" blocksize=777 ! ac3parse ! ukejocdec ! filesink location=reference.f32"
    print "timeout 25 gst-launch-1.0 -v filesrc location=\"$fixture\" blocksize=777 ! decodebin ! audio/x-raw,channels=2,rate=48000,format=F32LE ! filesink location=result.f32"
    print "cmp reference.f32 result.f32"
    print "test \"$(stat -c %%s reference.f32)\" = 73728"
    print "test \"$(stat -c %%s result.f32)\" = 73728"
    print "if timeout 10 gst-launch-1.0 -q fakesrc num-buffers=1 sizetype=fixed sizemax=35 filltype=zero ! \"$caps\" ! ukejocdec ! fakesink; then exit 1; fi"
    print ")"
    check++
    next
}
/^%files / {
    print
    print "%{_libdir}/gstreamer-1.0/libgstukejoc.so"
    files++
    next
}
/^%changelog$/ {
    print
    print "* Sat Dec 12 2026 Uke Linux Maintainers - 3.77.0-1"
    print "- Automatically render supported JOC streams in GStreamer applications."
    print ""
    logentry++
    next
}
{ print }
END { if(source!=1 || linker!=1 || build!=1 || check!=1 || install!=1 || files!=1 || logentry!=1) exit 1 }
