# RPM prep sets the three package versions before applying the incremental
# ukectl patches. Even an unchanged version in hunk context pins that patch
# to a single release and breaks the next replay.
function reject(reason) {
    printf "%s:%d: %s\n", FILENAME, FNR, reason > "/dev/stderr"
    failed = 1
}
FNR == 1 {
    manifest = package_fields = 0
    n = split(FILENAME, path, "/")
    release = path[n - 1]
}
/^\+%global[[:space:]]+uke_control_version[[:space:]]/ && path[n] == "packaging.patch" {
    if ($3 != release)
        reject("uke_control_version must match release directory " release)
}
/^diff --git / { manifest = package_fields = 0 }
/^\+\+\+ / {
    manifest = ($2 ~ /^(b\/)?(tools\/(fastrpc-integration|speaker-runtime)\/)?Cargo\.toml$/)
    package_fields = 0
    next
}
manifest && /^@@ / {
    # Zero-context diffs can omit [package]. Each of these manifests
    # starts with the section, name and version on the first three lines.
    package_fields = ($2 ~ /^-[0-3](,|$)/)
    next
}
manifest && /^[+ -]\[/ { package_fields = (substr($0, 2) == "[package]") }
manifest && package_fields && /^[+ -]version[[:space:]]*=/ {
    reject("let RPM prep set the package version and omit it from patch context")
}
END { exit failed }
