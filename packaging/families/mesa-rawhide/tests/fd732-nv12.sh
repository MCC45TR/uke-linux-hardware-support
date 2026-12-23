#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Compile both patched driver queries with controlled modifier support.
set -euo pipefail
src=$1/src/gallium/drivers/freedreno/freedreno_screen.c
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cat >"$tmp/query.c" <<'C'
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
enum pipe_format { PIPE_FORMAT_NV12, PIPE_FORMAT_P010, RGB, SAMPLE_ONLY };
enum { DRM_FORMAT_MOD_LINEAR, DRM_FORMAT_MOD_QCOM_COMPRESSED, DRM_FORMAT_MOD_QCOM_TILED3 };
struct pipe_screen { uint64_t chip_id; };
#define util_format_is_yuv(f) ((f) == PIPE_FORMAT_NV12 || (f) == PIPE_FORMAT_P010)
#define ARRAY_SIZE(a) ((int)(sizeof(a) / sizeof((a)[0])))
#define is_format_supported(p,f,m) ((void)(p), (void)(f), (m) <= DRM_FORMAT_MOD_QCOM_TILED3)
#define is_rendering_supported(p,f) ((f) != SAMPLE_ONLY)
C
for func in fd_screen_query_dmabuf_modifiers fd_screen_is_dmabuf_modifier_supported; do
    grep -B1 "^$func(" "$src" | head -1 >>"$tmp/query.c"
    sed -n "/^$func(/,/^}/p" "$src" >>"$tmp/query.c"
done
cat >>"$tmp/query.c" <<'C'
static void check(uint64_t id, enum pipe_format fmt, bool external)
{
    struct pipe_screen s = { id };
    int count = -1;
    uint64_t mods[] = {9, 9, 9, 9};
    unsigned int flags[] = {9, 9, 9, 9};
    fd_screen_query_dmabuf_modifiers(&s, fmt, 0, NULL, NULL, &count);
    assert(count == 3);
    fd_screen_query_dmabuf_modifiers(&s, fmt, 2, mods, flags, &count);
    assert(count == 3 && mods[2] == 9 && flags[2] == 9);
    fd_screen_query_dmabuf_modifiers(&s, fmt, 3, mods, flags, &count);
    assert(count == 3 && mods[3] == 9 && flags[3] == 9);
    for (unsigned i = 0; i < 3; ++i) {
        bool single = !external;
        assert(mods[i] == i && flags[i] == external);
        assert(fd_screen_is_dmabuf_modifier_supported(&s, i, fmt, NULL));
        assert(fd_screen_is_dmabuf_modifier_supported(&s, i, fmt, &single));
        assert(single == external);
    }
    bool unchanged = false;
    assert(!fd_screen_is_dmabuf_modifier_supported(&s, 9, fmt, &unchanged));
    assert(!unchanged);
    unchanged = true;
    assert(!fd_screen_is_dmabuf_modifier_supported(&s, 9, fmt, &unchanged));
    assert(unchanged);
}
int main(void)
{
    check(0x43030b00, PIPE_FORMAT_NV12, true);
    check(0xffff43030b00, PIPE_FORMAT_NV12, true);
    check(0x43030c00, PIPE_FORMAT_NV12, true);
    check(0x43030b01, PIPE_FORMAT_NV12, true);
    check(0x43030b00, PIPE_FORMAT_P010, true);
    check(0x43030b00, RGB, false);
    check(0x43030b00, SAMPLE_ONLY, true);
}
C
cc -std=c11 -O2 -Wall -Wextra -Werror "$tmp/query.c" -o "$tmp/query"
"$tmp/query"
