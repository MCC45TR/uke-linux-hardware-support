// SPDX-License-Identifier: MIT
// Byte-level VP9 assembly, alias lifetime and bounded writes without a VPU.
#include "internal.hpp"
#include <cassert>

using namespace irisva;

namespace irisva {
Buffer::~Buffer() = default;
}

template<class F> static void rejected(F fn) {
    try {
        fn();
        assert(false);
    } catch (const Error &err) {
        assert(err.status == VA_STATUS_ERROR_INVALID_BUFFER);
    }
}

static Vp9Picture picture(Buffer &b, size_t offset, size_t size, bool show, bool ten) {
    Vp9Picture p;
    p.has_params = true;
    p.params.profile = ten ? 2 : 0;
    p.params.bit_depth = ten ? 10 : 8;
    p.params.pic_fields.bits.subsampling_x = p.params.pic_fields.bits.subsampling_y = 1;
    p.params.pic_fields.bits.show_frame = show;
    p.params.frame_header_length_in_bytes = p.params.first_partition_size = 1;
    b.type = VASliceDataBufferType;
    b.vp9_data = std::make_shared<std::vector<uint8_t>>(offset + size + 7, 0x55);
    (*b.vp9_data)[offset] = 0x80 | (ten ? 0x10 : 0) | (show ? 2 : 0);
    p.slices.emplace_back(b, offset, size);
    return p;
}

static void assemble(unsigned n, bool show, bool ten) {
    Buffer b{};
    const auto profile = ten ? VAProfileVP9Profile2 : VAProfileVP9Profile0;
    auto p = picture(b, 13, n, show, ten);
    const auto *start = b.vp9_data->data() + 13;
    std::vector<uint8_t> expected(start, start + n);
    if (!show) {
        unsigned width = n < 256 ? 1 : n < 65536 ? 2 : n < 16777216 ? 3 : 4;
        const uint8_t marker = 0xc1 + (width - 1) * 8;
        expected.insert(expected.end(), {uint8_t(ten ? 0x98 : 0x88), marker});
        for (auto size : {n, 1u})
            for (unsigned i = 0; i < width; ++i)
                expected.push_back(uint8_t(size >> (8 * i)));
        expected.push_back(marker);
    }
    assert(b.capacity() == n + 20 && p.slices.front().data() == start);
    // A writer remapping before EndPicture cannot mutate or invalidate this slice.
    auto *writer = b.map_vp9();
    assert(writer + 13 != start);
    writer[13] ^= 0xff;
    b.vp9_data.reset();
    const auto packet = vp9_bitstream(profile, p);
    assert(packet.payload == start && packet.size() == expected.size());
    std::vector<uint8_t> output(expected.size() + 2, 0xce);
    rejected([&] { packet.write(output.data() + 1, expected.size() - 1); });
    assert(std::all_of(output.begin(), output.end(), [](uint8_t c) { return c == 0xce; }));
    packet.write(output.data() + 1, expected.size());
    assert(output.front() == 0xce && output.back() == 0xce);
    assert(std::equal(expected.begin(), expected.end(), output.begin() + 1));
}

int main() {
    for (bool ten : {false, true})
        for (bool show : {false, true})
            for (unsigned n : {255u, 256u, 4096u, 65535u, 65536u, 16777216u})
                assemble(n, show, ten);
    Buffer b{};
    auto bad = picture(b, 0, 128, true, true);
    bad.params.pic_fields.bits.show_frame = false;
    rejected([&] { vp9_bitstream(VAProfileVP9Profile2, bad); });
    assert(b.vp9_data->size() == 135);
    rejected([&] { Vp9Slice(b, 136, 0); });
    rejected([&] { Vp9Slice(b, 2, SIZE_MAX); });
    rejected([&] { Vp9Slice(b, SIZE_MAX, 4); });
    // While a mapping is live, take one bounded snapshot of just the slice.
    b.vp9_mapped = true;
    const auto mapped = picture(b, 19, 128, true, true);
    assert(mapped.slices.front().storage->size() == 128);
    assert(mapped.slices.front().data() != b.vp9_data->data() + 19);
    (*b.vp9_data)[19] = 0;
    assert(vp9_bitstream(VAProfileVP9Profile2, mapped).payload[0] == 0x92);
    // A hidden inter picture must use the first refreshed slot, here slot 3.
    b.vp9_mapped = false;
    auto inter = picture(b, 0, 128, false, false);
    inter.params.pic_fields.bits.frame_type = 1;
    inter.params.pic_fields.bits.error_resilient_mode = 1;
    (*b.vp9_data)[0] = 0x85;
    (*b.vp9_data)[1] = 4;
    (*b.vp9_data)[2] = 0;
    const auto packet = vp9_bitstream(VAProfileVP9Profile0, inter);
    assert(packet.tail[0] == 0x8b && packet.extra == 5);
}
