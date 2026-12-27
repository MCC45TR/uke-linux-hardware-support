// SPDX-License-Identifier: MIT
#include "decode-queues.hpp"
#include <array>

// The byte markers exercise the VA parser and the capture contract. They
// are not an encoded media fixture. Validate real pixels separately.
constexpr unsigned payload = 4099, prefix = 41, suffix = 7;
struct Fixture : DecodeQueues {
    std::array<uint8_t, payload + 1024> result{};
    void check_bytes(int device, off_t off, unsigned size) {
        assert(size >= payload && size <= result.size());
        assert(pread(device, result.data(), size, off) == size);
        const auto marker = uint8_t(0x51 + (frames % 32));
        for (unsigned i = size - payload + 3; i < size; ++i)
            assert(result[i] == marker);
    }
} state;
extern "C" int ioctl(int fd, unsigned long request, ...) noexcept {
    va_list args;
    va_start(args, request);
    auto *arg = va_arg(args, void *);
    va_end(args);
    return handle_decode_ioctl(state, fd, request, arg);
}

static void decode(const char *so, VAProfile profile, unsigned h, bool imported, unsigned count) {
    const bool ten = profile == VAProfileHEVCMain10;
    const bool hevc = ten || profile == VAProfileHEVCMain;
    state = {};
    state.pitch = ten ? 7680 : 3840;
    wc = coherent = 0;
    assert(!unsetenv("IRIS_VAAPI_COPY") && !unsetenv("IRIS_VAAPI_DUMP"));
    Display d(so, 4 * slot);
    auto &v = d.v;
    auto *ctx = &d.ctx;
    VAConfigID config;
    OK(v.vaCreateConfig(ctx, profile, VAEntrypointVLD, nullptr, 0, &config));
    VAContextID id;
    VASurfaceID surfaces[pool];
    const unsigned fmt = ten ? VA_RT_FORMAT_YUV420_10 : VA_RT_FORMAT_YUV420;
    OK(v.vaCreateSurfaces2(ctx, fmt, width, h, surfaces, pool, nullptr, 0));
    int exported[pool];
    for (unsigned i = 0; i < pool; ++i) {
        VADRMPRIMESurfaceDescriptor desc{};
        OK(v.vaExportSurfaceHandle(ctx, surfaces[i], VA_SURFACE_ATTRIB_MEM_TYPE_DRM_PRIME_2,
                                   VA_EXPORT_SURFACE_READ_ONLY | VA_EXPORT_SURFACE_COMPOSED_LAYERS,
                                   &desc));
        assert(desc.num_objects == 1 && desc.layers[0].pitch[0] == state.pitch &&
               desc.layers[0].offset[1] == rows * state.pitch);
        exported[i] = desc.objects[0].fd;
        if (imported) {
            OK(v.vaDestroySurfaces(ctx, &surfaces[i], 1));
            VASurfaceAttrib a[2]{};
            a[0].type = VASurfaceAttribMemoryType;
            a[0].value.type = VAGenericValueTypeInteger;
            a[0].value.value.i = VA_SURFACE_ATTRIB_MEM_TYPE_DRM_PRIME_2;
            a[1].type = VASurfaceAttribExternalBufferDescriptor;
            a[1].value.type = VAGenericValueTypePointer;
            a[1].value.value.p = &desc;
            a[1].flags = a[0].flags = VA_SURFACE_ATTRIB_SETTABLE;
            OK(v.vaCreateSurfaces2(ctx, fmt, width, h, &surfaces[i], 1, a, 2));
        }
    }
    OK(v.vaCreateContext(ctx, config, width, h, VA_PROGRESSIVE, surfaces, pool, &id));
    const unsigned alloc = wc + coherent;
    for (unsigned i = 0; i < count; ++i) {
        const auto pos = i % pool;
        state.target = inode(exported[pos]);
        OK(v.vaBeginPicture(ctx, id, surfaces[pos]));
        VABufferID ids[3];
        std::array<uint8_t, prefix + payload + suffix> bytes{};
        memset(bytes.data() + prefix, 0x51 + (i % 32), payload);
        auto submit = [&](auto &p, auto &sl) {
            p.CurrPic.picture_id = surfaces[pos];
            for (auto &ref : p.ReferenceFrames)
                ref.picture_id = VA_INVALID_SURFACE;
            sl.slice_data_size = payload;
            sl.slice_data_offset = prefix;
            sl.slice_data_flag = VA_SLICE_DATA_FLAG_ALL;
            OK(v.vaCreateBuffer(ctx, id, VAPictureParameterBufferType, sizeof(p), 1, &p, &ids[0]));
            OK(v.vaCreateBuffer(ctx, id, VASliceParameterBufferType, sizeof(sl), 1, &sl, &ids[1]));
        };
        if (hevc) {
            VAPictureParameterBufferHEVC p{};
            VASliceParameterBufferHEVC sl{};
            p.pic_fields.bits.chroma_format_idc = 1;
            p.pic_width_in_luma_samples = width;
            p.pic_height_in_luma_samples = h;
            p.bit_depth_luma_minus8 = p.bit_depth_chroma_minus8 = ten ? 2 : 0;
            p.log2_diff_max_min_luma_coding_block_size = 3;
            p.sps_max_dec_pic_buffering_minus1 = 5;
            p.slice_parsing_fields.bits.IntraPicFlag = 1;
            p.slice_parsing_fields.bits.IdrPicFlag = 1;
            sl.LongSliceFlags.fields.slice_type = 2;
            sl.LongSliceFlags.fields.LastSliceOfPic = 1;
            sl.slice_data_byte_offset = 3;
            bytes[prefix] = 0x26;
            bytes[prefix + 1] = 1;
            bytes[prefix + 2] = 0xae;
            submit(p, sl);
        } else {
            VAPictureParameterBufferH264 p{};
            VASliceParameterBufferH264 sl{};
            p.picture_width_in_mbs_minus1 = width / 16 - 1;
            p.picture_height_in_mbs_minus1 = h / 16 - 1;
            p.seq_fields.bits.chroma_format_idc = 1;
            p.seq_fields.bits.frame_mbs_only_flag = 1;
            p.seq_fields.bits.direct_8x8_inference_flag = 1;
            p.num_ref_frames = 4;
            sl.slice_type = 2;
            bytes[prefix] = 0x65;
            bytes[prefix + 1] = 0xb8;
            bytes[prefix + 2] = 0x40;
            submit(p, sl);
        }
        OK(v.vaCreateBuffer(ctx, id, VASliceDataBufferType, bytes.size(), 1, bytes.data(), &ids[2]));
        OK(v.vaRenderPicture(ctx, id, ids, 3));
        for (auto b : ids)
            OK(v.vaDestroyBuffer(ctx, b));
        OK(v.vaEndPicture(ctx, id));
        OK(v.vaSyncSurface(ctx, surfaces[pos]));
        unsigned receipt = 0;
        assert(state.done == i + 1);
        assert(pread(exported[pos], &receipt, sizeof(receipt), 0) == sizeof(receipt));
        assert(receipt == i + 1);
    }
    OK(v.vaDestroyContext(ctx, id));
    OK(v.vaDestroySurfaces(ctx, surfaces, pool));
    OK(v.vaDestroyConfig(ctx, config));
    for (int fd : exported)
        assert(!close(fd));
    assert(state.frames == count && state.done == count && state.direct == count && !state.syncs);
    assert(state.delay_reads == 3 && state.delay_writes == 3 && state.stops == 2);
    assert(wc + coherent == alloc && alloc == pool);
    printf("profile=%d height=%u import=%u frames=%u same-object=%u delay-mask=%u extra-alloc=0 syncs=0\n",
           int(profile), h, imported, count, state.done, state.delay_reads);
}

int main(int argc, char **argv) {
    const unsigned count = options(argc, argv);
    assert(!legacy);
    for (bool imported : {false, true}) {
        for (auto profile : {VAProfileH264ConstrainedBaseline, VAProfileH264Main, VAProfileH264High,
                             VAProfileHEVCMain, VAProfileHEVCMain10}) {
            decode(argv[1], profile, height, imported, count);
            if (profile == VAProfileHEVCMain || profile == VAProfileHEVCMain10)
                decode(argv[1], profile, rows, imported, count);
        }
    }
}
