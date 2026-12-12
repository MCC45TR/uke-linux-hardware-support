// SPDX-License-Identifier: MIT
// Memory contract only. This does not exercise a decoder, encoder or display.
#include "p010-transfer.hpp"
#include <cassert>
#include <vector>

using namespace irisva;
using Bytes = std::vector<std::uint8_t>;

static void verify(std::size_t src_stride, std::size_t dst_stride, bool parallel, std::size_t height = 2160) {
    constexpr std::size_t width = 3840, bytes = width * 2;
    constexpr std::size_t src_start = 128, dst_start = 256;
    const std::size_t src_uv = src_start + src_stride * 2176;
    const std::size_t dst_uv = dst_start + dst_stride * 2208;
    Bytes src(src_uv + src_stride * (height / 2) + 128, 0x55);
    Bytes dst(dst_uv + dst_stride * (height / 2) + 256, 0xa5);
    Bytes expected = dst;
    P010Transfer transfer;
    if (parallel)
        transfer.prepare();
    assert(transfer.parallel() == parallel);
    for (unsigned frame = 0; frame < 60; ++frame) {
        for (unsigned plane = 0; plane < 2; ++plane) {
            const auto start = plane ? src_uv : src_start;
            const auto out = plane ? dst_uv : dst_start;
            for (std::size_t row = 0; row < (plane ? height / 2 : height); ++row) {
                auto *line = src.data() + start + row * src_stride;
                for (std::size_t col = 0; col < width; ++col) {
                    const std::uint16_t sample =
                        ((row * 73 + col * 17 + plane * 109 + frame) % 1024) << 6;
                    std::memcpy(line + col * 2, &sample, 2);
                }
                std::memcpy(expected.data() + out + row * dst_stride, line, bytes);
            }
        }
        transfer.copy({dst.data() + dst_start, src.data() + src_start,
                       dst_stride, src_stride, bytes, height},
                      {dst.data() + dst_uv, src.data() + src_uv,
                       dst_stride, src_stride, bytes, height / 2});
        assert(dst == expected);
    }
}

int main() {
    static_assert(sizeof(std::uint16_t) == 2);
    assert(P010Transfer::eligible(3840, 2160));
    assert(P010Transfer::eligible(3840, 2176));
    assert(!P010Transfer::eligible(3840, 2161));
    assert(!P010Transfer::eligible(3839, 2160));
    verify(7680, 7680, true);
    verify(7936, 7808, true);
    verify(7808, 7680, true, 2176);
    verify(7680, 7936, false);
}
