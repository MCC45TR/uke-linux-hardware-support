# SPDX-License-Identifier: MIT
# Update the face overlay in a signed parent that already ships face unlock.
function once(key) {
    if (++seen[key] != 1) {
        print "Unexpected duplicate in parent spec: " key > "/dev/stderr"
        exit 1
    }
}
/^%global uke_control_version / {
    once("version")
    print "%global uke_control_version " version
    next
}
/^Provides: uke-control\(face-unlock-guided-v1\) = 1$/ {
    once("provides")
    print
    print "Provides: uke-control(face-unlock-motion-v1) = 1"
    print "Provides: uke-control(face-unlock-quality-v1) = 1"
    print "Provides: uke-control(face-unlock-options-v1) = 1"
    print "Provides: uke-control(face-unlock-vault-v1) = 1"
    print "Provides: uke-control(face-unlock-low-light-v1) = 1"
    print "Provides: uke-control(face-unlock-parallel-v1) = 1"
    print "Provides: uke-control(face-unlock-fill-v1) = 1"
    next
}
/^Provides: uke-control\(face-unlock-motion-v1\) = 1$/ { next }
/^Provides: uke-control\(face-unlock-quality-v1\) = 1$/ { next }
/^Provides: uke-control\(face-unlock-options-v1\) = 1$/ { next }
/^Provides: uke-control\(face-unlock-vault-v1\) = 1$/ { next }
/^Provides: uke-control\(face-unlock-(low-light|parallel|fill)-v1\) = 1$/ { next }
/^printf .*'%\{SOURCE9911\}' \| sha256sum -c --strict$/ {
    once("hash")
    sub(/[[:xdigit:]]{64}/, source_sha)
    print
    next
}
/^%changelog[[:space:]]*$/ {
    once("changelog")
    print
    print "* " date " Uke Linux Maintainers - " version "-1"
    print "- Improve dim face localization and report optional screen fill levels to Plasma.\n"
    next
}
{ print }
END {
    if (length(seen) != 4 || source_sha !~ /^[0-9a-f]+$/ || length(source_sha) != 64 ||
        version !~ /^[0-9]+\.[0-9]+\.[0-9]+$/ || !date)
        exit 1
}
