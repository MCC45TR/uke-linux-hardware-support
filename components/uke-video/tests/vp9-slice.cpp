// SPDX-License-Identifier: MIT
#include "internal.hpp"
#include <cassert>

using namespace irisva;

// Header and ownership fixtures only. No media is rendered by this test.
static Vp9Picture picture(unsigned size, bool show) {
    Vp9Picture p;
    p.has_params = true;
    p.params.profile = 2;
    p.params.bit_depth = 10;
    p.params.pic_fields.bits.subsampling_x = p.params.pic_fields.bits.subsampling_y = 1;
    p.params.pic_fields.bits.show_frame = show;
    p.params.frame_header_length_in_bytes = p.params.first_partition_size = 1;
    p.slices.emplace_back();
    auto &bytes = p.slices[0].bytes;
    bytes.assign(size, 0x55);
    bytes[0] = show ? 0x92 : 0x90;
    return p;
}

int main() {
    auto visible = picture(4096, true);
    const auto *allocation = visible.slices[0].bytes.data();
    auto result = vp9_bitstream(VAProfileVP9Profile2, visible);
    assert(result.data() == allocation && result == picture(4096, true).slices[0].bytes);

    for (unsigned n : {255u, 256u, 65535u, 65536u}) {
        auto hidden = picture(n, false);
        auto expected = hidden.slices[0].bytes;
        const unsigned width = n < 256 ? 1 : (n < 65536 ? 2 : 3);
        const uint8_t marker = 0xc1 + (width - 1) * 8;
        expected.insert(expected.end(), {0x98, marker});
        for (auto size : {n, 1u})
            for (unsigned i = 0; i < width; ++i)
                expected.push_back(uint8_t(size >> (8 * i)));
        expected.push_back(marker);
        assert(vp9_bitstream(VAProfileVP9Profile2, hidden) == expected);
    }
    auto bad = picture(128, true);
    bad.params.pic_fields.bits.show_frame = false;
    try {
        vp9_bitstream(VAProfileVP9Profile2, bad);
        assert(false);
    } catch (const Error &err) {
        assert(err.status == VA_STATUS_ERROR_INVALID_BUFFER);
        assert(bad.slices[0].bytes.size() == 128);
    }
}
