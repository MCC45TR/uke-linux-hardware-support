# SPDX-License-Identifier: MIT
# Read one Fedora Rawhide ARM64 builder-live log. DNF counts must agree
# within a transaction. Never use output from the package build as a row.
function reject(message) {
    print id ": " message " at line " NR > "/dev/stderr"
    failed = 1
    exit 1
}
# The upload can already carry the dist tag. Mock can also expand it at
# the end or before a downstream suffix. Compare literal EVRs (including ^).
function matches_srpm(file, evr, prefix, suffix, split_at) {
    evr = version
    sub(/^[0-9]+:/, "", evr)
    prefix = package "-"
    suffix = ".src.rpm"
    if (file == prefix evr suffix) return 1
    if (evr ~ /[.]fc[0-9]+([.]|$)/) return 0
    if (file == prefix evr ".fc46" suffix) return 1
    if (!match(evr, /-[0-9]+[.]/)) return 0
    split_at = RSTART + RLENGTH - 1
    return file == prefix substr(evr, 1, split_at - 1) ".fc46" substr(evr, split_at) suffix
}
BEGIN {
    project = "uke-linux-dev"
    chroot = "fedora-rawhide-aarch64"
    expected["build_id"] = id
    expected["task_id"] = id "-" chroot
    expected["package_name"] = package
    expected["package_version"] = version
    expected["chroot"] = chroot
    expected["project_dirname"] = expected["project_name"] = project
    expected["project_owner"] = "mcc45tr"
    url = "https://download.copr.fedorainfracloud.org/results/mcc45tr/" project "/" chroot "/"
    OFS = "\t"
}
NR < 100 && /^ '/ {
    split($0, fields, "'")
    key = fields[2]
    if (key in expected) {
        value = (key == "build_id" ? expected[key] : "'" expected[key] "'")
        if (++header[key] != 1 || $0 != " '" key "': " value ",")
            reject("unexpected " key)
    }
    if (key == "repos" && $0 == " 'repos': [{'baseurl': '" url "',") repo++
}
/^ +'id': 'copr_base',/ && NR < 100 { base++; next }
$0 == "Start: installing minimal buildroot with dnf5" {
    for (key in expected) if (header[key] != 1) reject("missing " key)
    if (repo != 1 || base != 1 || phase) reject("unexpected repository or buildroot")
    phase = 1; next
}
$0 == "Finish: installing minimal buildroot with dnf5" {
    if (phase != 1 || state || !complete) reject("incomplete buildroot")
    complete = 0
    phase = 2; next
}
/^Start: build phase for / {
    if (phase != 2 || srpm || NF != 5 || !matches_srpm($5))
        reject("unexpected source package")
    srpm = $5
    next
}
/^Start: build setup for / {
    if (phase != 2 || !srpm || NF != 5 || $5 != srpm) reject("invalid build setup")
    phase = 3; next
}
/^Finish: build setup for / {
    if (phase != 3 || NF != 5 || $5 != srpm || state || !(complete || empty)) reject("incomplete build setup")
    phase = 4; next
}
/^Finish: build phase for / {
    if (phase != 4 || NF != 5 || $5 != srpm) reject("incomplete build phase")
    phase = 5; next
}
$0 == "RPMResults finished" {
    if (phase != 5) reject("unexpected result")
    phase = 6; next
}
/skipped OpenPGP/ {
    if (state != "running" || warned || $0 !~ /^Warning: skipped OpenPGP checks for [1-9][0-9]* packages? from repository: copr_base$/ || $6 != rows)
        reject("cannot account for skipped signature checks")
    warned = 1; next
}
phase == 1 || phase == 3 {
    if ($0 == "Nothing to do.") {
        if (state) reject("interrupted transaction")
        empty = 1
    } else if ($0 ~ /^Package +Arch +Version +Repository +Size *$/) {
        if (state) reject("overlapping transactions")
        state = "table"
    } else if ($0 == "Transaction Summary:") {
        if (state != "table" || !total) reject("missing package table")
        state = "summary"
    } else if (state == "summary" && NF) {
        if ($0 !~ /^ +Installing: +[1-9][0-9]* packages?$/ || $2 != total)
            reject("incomplete package table")
        state = "install"
    } else if ($0 == "Running transaction") {
        if (state != "install") reject("missing install summary")
        state = "running"
    } else if ($0 == "Complete!") {
        if (state != "running" || (rows && !warned)) reject("incomplete transaction")
        complete++
        state = ""
        total = rows = warned = 0
    } else if (state == "table" && $2 ~ /^(aarch64|noarch)$/) {
        total++
        if ($4 == "fedora") next
        if ($4 != "copr_base" || $1 !~ /^[a-zA-Z0-9][a-zA-Z0-9_+.-]*$/ ||
            $3 !~ /^[0-9]+:[0-9a-zA-Z.+_~^]+-[0-9a-zA-Z.+_~^]+$/ || seen[$1,$2]++)
            reject("ambiguous dependency row")
        rows++
        print $1, $2, $3
    } else if ($4 == "copr_base") {
        reject("unexpected dependency row")
    }
}
END {
    if (!failed && phase != 6) reject("missing completed build")
}
