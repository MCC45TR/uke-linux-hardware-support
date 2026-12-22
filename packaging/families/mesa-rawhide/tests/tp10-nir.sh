#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Check the shader scaling block against the signed color reference. New
# lowering code needs an explicit review even if the old model still passes.
set -euo pipefail
export LC_ALL=C
tmp=$(mktemp -d)
trap 'rm -r -- "$tmp"' EXIT
if [[ ${1:-} == --source-only ]]; then
    cd "$(dirname "$0")/../references/recipe"
    reference=tp10-color.c
    # Reconstruct added and context lines of the NIR hunk, excluding deletions.
    awk '/^\+\+\+ / {nir=($2=="b/src/compiler/nir/nir_lower_tex.c");next}
        /^--- / {nir=0} nir && /^[+ ]/ {print substr($0,2)}' p030-freedreno-egl.patch > "$tmp/hunk"
    nir=$tmp/hunk
else
    nir=$1/src/compiler/nir/nir_lower_tex.c
    reference=$2
fi
extract() {
    awk '/^   if \(bpc != 8 && .*yuv_native_unorm_external/ {n++; active=1}
         active {print}
         /^   }$/ {active=0}
         END {if (n!=1 || active) exit 1}' "$1"
}
grep -Fxq "    const unsigned texture_index = 31;" "$reference"
grep -Fxq "    tex_options config = { .yuv_native_unorm_external = native ? 1u << texture_index : 0 };" "$reference"
grep -Fxq "int main(void)" "$reference"
extract "$reference" > "$tmp/reference"
extract "$nir" > "$tmp/scaling"
diff -u "$tmp/reference" "$tmp/scaling"
if [[ $1 == --source-only ]]; then
    echo 'TP10 patch and color model agree on NIR scaling.'
    exit 0
fi

# Reuse the reference's matrix and independent double-precision oracle.
# Exercise every native code on each axis, rather than only upscaled 8-bit
# samples. A second active texture catches accidental whole-mask tests.
sed -e '/^int main(void)/,$d' \
    -e 's/const unsigned texture_index = 31;/const unsigned texture_index = slot;/' \
    -e 's/native ? 1u << texture_index : 0/native ? 1u << slot : 1u << (slot ^ 1u)/' \
    "$reference" > "$tmp/model.h"
cat > "$tmp/check.c" <<'C'
static unsigned slot;
#include "model.h"
int main(void)
{
    const float *spaces[] = {util_ycbcr_bt601_coeffs, util_ycbcr_bt709_coeffs,
                             util_ycbcr_bt2020_coeffs};
    unsigned checks = 0;
    for (unsigned depth = 8; depth <= 12; depth += 2) {
        const unsigned mid = 1u << (depth - 1);
        for (unsigned s = 0; s < 3; ++s)
        for (unsigned full = 0; full < 2; ++full)
        for (unsigned axis = 0; axis < 3; ++axis)
        for (unsigned code = 0; code < (1u << depth); ++code) {
            unsigned codes[] = {mid, mid, mid};
            codes[axis] = code;
            double want[3];
            expected(want, codes, depth, full, spaces[s]);
            for (slot = 0; slot < 32; ++slot)
            for (unsigned native = 0; native < 2; ++native) {
                float got[3];
                convert(got, codes, depth, full, native, spaces[s]);
                for (unsigned k = 0; k < 3; ++k) {
                    if (!(fabs(got[k] - want[k]) < 0.000002)) {
                        fprintf(stderr, "TP10 mismatch depth=%u space=%u full=%u axis=%u "
                                "code=%u slot=%u native=%u channel=%u\n",
                                depth,s,full,axis,code,slot,native,k);
                        return 1;
                    }
                }
                ++checks;
            }
        }
    }
    printf("Verified %u YCbCr samples across 32 texture slots.\n", checks);
    return checks != 6193152u;
}
C
cc -std=c11 -O2 -Wall -Wextra -Werror -I"$1/src" "$tmp/check.c" -o "$tmp/check"
"$tmp/check"
