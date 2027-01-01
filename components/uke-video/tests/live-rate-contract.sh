#!/usr/bin/env bash
# Host-only checks of the actual live rate functions; no codec or firmware.
set -Eeuo pipefail
root=$(realpath "${1:?Pass the prepared backend source}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cat > "$work/check.cpp" <<'CPP'
#include "internal.hpp"
#include <linux/videodev2.h>
#include <sys/ioctl.h>
#include <algorithm>
#include <cassert>
#include <cerrno>
#include <cstdarg>
#include <cstdio>
#include <limits>
using namespace irisva;
namespace contract {
constexpr unsigned OUTPUT = V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE;
constexpr unsigned CAPTURE = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
CPP
for fn in call checked set_bitrate set_frame_rate; do
    awk -v name="$fn" '$0 ~ "^(int|void) " name "\\(" {emit=1}
        emit {print} emit && /^}/ {exit}' "$root/src/encoder.cpp" >> "$work/check.cpp"
done
cat >> "$work/check.cpp" <<'CPP'
struct Session {
    int fd = 42;
    EncodeSettings settings;
    unsigned stream_fps_num, stream_fps_den;
    explicit Session(const EncodeSettings &s)
        : settings(s), stream_fps_num(s.fps_num), stream_fps_den(s.fps_den) {}
CPP
for fn in set_scaled_bitrate start_frame_rate update_rate; do
    awk -v name="$fn" '$0 ~ "^    void " name "\\(" {emit=1}
        emit {print} emit && /^    }/ {exit}' "$root/src/encoder.cpp" >> "$work/check.cpp"
done
cat >> "$work/check.cpp" <<'CPP'
};
}
namespace {
// The fake admits at most `limit` fps, as Iris does for the session size.
unsigned limit = 120, fps[2];
int bitrate, peak;
}
extern "C" int __wrap_ioctl(int fd, unsigned long request, ...) {
    assert(fd == 42);
    va_list args; va_start(args, request);
    void *arg = va_arg(args, void *); va_end(args);
    if (request == VIDIOC_QUERYCTRL) {
        auto &range = *static_cast<v4l2_queryctrl *>(arg);
        range.type = V4L2_CTRL_TYPE_INTEGER; range.flags = 0;
        range.minimum = 1; range.maximum = 245000000; range.step = 1;
        return 0;
    }
    if (request == VIDIOC_S_CTRL) {
        const auto &control = *static_cast<v4l2_control *>(arg);
        (control.id == V4L2_CID_MPEG_VIDEO_BITRATE ? bitrate : peak) = control.value;
        return 0;
    }
    assert(request == VIDIOC_S_PARM);
    auto &parm = *static_cast<v4l2_streamparm *>(arg);
    const bool capture = parm.type == contract::CAPTURE;
    auto &rate = capture ? parm.parm.capture.timeperframe : parm.parm.output.timeperframe;
    if (rate.denominator > limit * rate.numerator) { errno = ENOMEM; return -1; }
    fps[capture] = rate.denominator / rate.numerator;
    return 0;
}
int main() {
    EncodeSettings s{};
    s.rate_control = VA_RC_CBR;
    s.bitrate = s.peak_bitrate = 5000000; s.fps_num = 30; s.fps_den = 1;
    contract::Session e(s);
    e.start_frame_rate(s);
    assert(fps[0] == 30 && fps[1] == 30 && !bitrate);
    // An accepted rate reaches Iris and leaves the requested bitrate alone.
    for (unsigned rate : {15u, 60u, 30u}) {
        s.fps_num = rate; e.update_rate(s);
        assert(fps[0] == rate && fps[1] == rate && bitrate == 5000000 && peak == 5000000);
    }
    s.bitrate = s.peak_bitrate = 1500000; e.update_rate(s);
    assert(bitrate == 1500000 && peak == 1500000);
    // A refused rate keeps 30 fps, so the budget per picture must shrink.
    s.fps_num = 300; e.update_rate(s);
    assert(fps[0] == 30 && fps[1] == 30 && bitrate == 150000 && peak == 150000);
    s.fps_num = 30; e.update_rate(s);
    assert(bitrate == 1500000);
    // Peak scaling stays within the control range.
    s.fps_num = 1; limit = 0; s.peak_bitrate = 245000000; e.update_rate(s);
    assert(bitrate == 45000000 && peak == 245000000);
    // An absurd initial rate starts at one that Iris admits.
    limit = 120; s.fps_num = 500; s.bitrate = s.peak_bitrate = 5000000;
    contract::Session high(s);
    high.start_frame_rate(s);
    assert(fps[0] == 62 && fps[1] == 62 && high.stream_fps_num == 62 && bitrate == 620000);
    // Rates up to 30 fps, and CQP sessions, still fail.
    bool failed = false;
    limit = 20; s.fps_num = 30;
    try { contract::Session low(s); low.start_frame_rate(s); } catch (const Error &) { failed = true; }
    assert(failed); failed = false;
    limit = 120; s.fps_num = 500; s.rate_control = VA_RC_CQP;
    try { contract::Session cqp(s); cqp.start_frame_rate(s); } catch (const Error &) { failed = true; }
    assert(failed);
    std::puts("Live bitrate and frame rate changes, refusal and initial rate: PASS (host only)");
}
CPP
g++ -std=c++17 -O2 -Wall -Wextra -Werror $(pkg-config --cflags libva) \
    -I"$root/src" "$work/check.cpp" -Wl,--wrap=ioctl -o "$work/check"
"$work/check"
