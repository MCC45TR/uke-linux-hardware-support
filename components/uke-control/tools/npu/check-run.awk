# SPDX-License-Identifier: GPL-2.0-only
# Inspect b13548 output from one Qwen3 reference process at a time.
/ggml-hex: HTP[0-9]+ new session/ {
    sessions++
    if (!/ggml-hex: HTP0 new session : session-id [0-9]+ domain-id (3|100000) /) bad++
}
/ggml-hex: .*([Ff]ailed|[Ee]rror|not supported on this device|defaulting to|using defaults)/ { failures++ }
/offloaded .* layers to GPU/ {
    layers++
    if (backend == "cpu" ? !/offloaded 0\/29 layers to GPU[[:space:]]*$/ : !/offloaded 29\/29 layers to GPU[[:space:]]*$/) bad++
}
/ggml-hex: HTP[0-9]+ profile-op / { profiles++ }
/ggml-hex: HTP0 profile-op MUL_MAT[|_+]/ && /[|]usec [1-9][0-9]* cycles [1-9][0-9]* start / {
    if (/[|]hmx-/) hmx++
    if (/[|]hvx-/) hvx++
}
END {
    if (backend == "cpu") {
        if (sessions || layers != 1 || profiles || bad) exit 1
    } else if (backend == "htp") {
        if (failures || bad || sessions != 1 || layers != 1) exit 1
        if (profile) {
            if (!hmx && !hvx) exit 1
            printf "HTP0 timed matrix operations: HMX %d, HVX %d\n", hmx, hvx
        } else if (profiles) exit 1
    } else exit 1
}
