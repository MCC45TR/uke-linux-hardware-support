// SPDX-License-Identifier: MIT
#include "decode-queues.hpp"
#include <array>
#include <new>

constexpr unsigned payload = 65539, prefix = 41, suffix = 7;
struct Fixture : DecodeQueues {
    unsigned hidden = 0, bytes = 0, allocations = 0, extensions = 0, snapshots = 0;
    bool watch = false;
    std::array<uint8_t, payload + 11> expected{}, result{};
    void check_bytes(int device, off_t off, unsigned size) {
        assert(size == bytes);
        assert(pread(device, result.data(), size, off) == size);
        assert(!memcmp(result.data(), expected.data(), size));
    }
} state;
// Count exact payload, extension and remap allocations during render and submit.
// The fixture input length and guards distinguish them from general allocations.
void *operator new(size_t n) {
    if (state.watch) {
        if (n == payload)
            ++state.allocations;
        if (n == payload + 11)
            ++state.extensions;
        if (n == payload + prefix + suffix)
            ++state.snapshots;
    }
    void *p = malloc(n ? n : 1);
    if (!p)
        throw std::bad_alloc();
    return p;
}
void operator delete(void *p) noexcept {
    free(p);
}
void operator delete(void *p, size_t) noexcept {
    free(p);
}
extern "C" int ioctl(int fd, unsigned long request, ...) noexcept {
    va_list args;
    va_start(args, request);
    auto *arg = va_arg(args, void *);
    va_end(args);
    return handle_decode_ioctl(state, fd, request, arg);
}

enum Mode { Closed, Remap, Open };
static void decode(const char *so, bool ten, unsigned count, Mode mode) {
    state = {};
    state.pitch = ten ? 7680 : 3840;
    wc = coherent = 0;
    assert(!unsetenv("IRIS_VAAPI_COPY"));
    assert(!unsetenv("IRIS_VAAPI_DUMP"));
    Display d(so, 4 * slot);
    auto &v = d.v;
    auto *ctx = &d.ctx;
    VAConfigID config;
    OK(v.vaCreateConfig(ctx, ten ? VAProfileVP9Profile2 : VAProfileVP9Profile0, VAEntrypointVLD,
                        nullptr, 0, &config));
    VAContextID id;
    VASurfaceID surfaces[pool];
    OK(v.vaCreateSurfaces2(ctx, ten ? VA_RT_FORMAT_YUV420_10 : VA_RT_FORMAT_YUV420, width, height,
                           surfaces, pool, nullptr, 0));
    OK(v.vaCreateContext(ctx, config, width, height, VA_PROGRESSIVE, surfaces, pool, &id));
    int exported[pool];
    for (unsigned i = 0; i < pool; ++i) {
        VADRMPRIMESurfaceDescriptor desc{};
        OK(v.vaExportSurfaceHandle(ctx, surfaces[i], VA_SURFACE_ATTRIB_MEM_TYPE_DRM_PRIME_2,
                                   VA_EXPORT_SURFACE_READ_ONLY | VA_EXPORT_SURFACE_COMPOSED_LAYERS,
                                   &desc));
        assert(desc.num_objects == 1 && desc.layers[0].pitch[0] == state.pitch &&
               desc.layers[0].offset[1] == rows * state.pitch);
        exported[i] = desc.objects[0].fd;
    }
    for (unsigned i = 0; i < count; ++i) {
        unsigned pos = i % pool;
        bool show = (i % 5) != 0;
        state.target = inode(exported[pos]);
        OK(v.vaBeginPicture(ctx, id, surfaces[pos]));
        VADecPictureParameterBufferVP9 p{};
        p.frame_width = width;
        p.frame_height = height;
        p.profile = ten ? 2 : 0;
        p.bit_depth = ten ? 10 : 8;
        p.pic_fields.bits.subsampling_x = p.pic_fields.bits.subsampling_y = 1;
        p.pic_fields.bits.show_frame = show;
        p.frame_header_length_in_bytes = p.first_partition_size = 1;
        VASliceParameterBufferVP9 sl{};
        sl.slice_data_size = payload;
        sl.slice_data_offset = prefix;
        sl.slice_data_flag = VA_SLICE_DATA_FLAG_ALL;
        VABufferID ids[3];
        OK(v.vaCreateBuffer(ctx, id, VAPictureParameterBufferType, sizeof(p), 1, &p, &ids[0]));
        OK(v.vaCreateBuffer(ctx, id, VASliceParameterBufferType, sizeof(sl), 1, &sl, &ids[1]));
        OK(v.vaCreateBuffer(ctx, id, VASliceDataBufferType, prefix + payload + suffix, 1, nullptr,
                            &ids[2]));
        void *mapped = nullptr;
        OK(v.vaMapBuffer(ctx, ids[2], &mapped));
        auto *bytes = static_cast<uint8_t *>(mapped);
        memset(bytes, 0x69, prefix + payload + suffix);
        memset(bytes + prefix, uint8_t(i + 1), payload);
        bytes[prefix] = 0x80 | (ten ? 0x10 : 0) | (show ? 2 : 0);
        memcpy(state.expected.data(), bytes + prefix, payload);
        state.bytes = payload;
        if (!show) {
            ++state.hidden;
            const uint8_t tail[] = {uint8_t(ten ? 0x98 : 0x88), 0xd1, 3, 0, 1, 1, 0, 0, 0xd1};
            memcpy(state.expected.data() + payload, tail, sizeof(tail));
            state.bytes += sizeof(tail);
        }
        if (mode != Open)
            OK(v.vaUnmapBuffer(ctx, ids[2]));
        state.watch = true;
        OK(v.vaRenderPicture(ctx, id, ids, 3));
        if (mode != Closed) {
            if (mode == Remap)
                OK(v.vaMapBuffer(ctx, ids[2], &mapped));
            memset(mapped, 0, prefix + payload + suffix);
            OK(v.vaUnmapBuffer(ctx, ids[2]));
        }
        for (auto b : ids)
            OK(v.vaDestroyBuffer(ctx, b));
        OK(v.vaEndPicture(ctx, id));
        state.watch = false;
        assert(state.done == i + 1);
        unsigned receipt = 0;
        assert(pread(exported[pos], &receipt, sizeof(receipt), 0) == sizeof(receipt) &&
               receipt == i + 1);
        OK(v.vaSyncSurface(ctx, surfaces[pos]));
    }
    OK(v.vaDestroyContext(ctx, id));
    OK(v.vaDestroySurfaces(ctx, surfaces, pool));
    OK(v.vaDestroyConfig(ctx, config));
    for (int fd : exported)
        assert(!close(fd));
    assert(state.frames == count && state.done == count && state.stops == 2 && !state.syncs);
    assert(state.direct == count && state.delay_writes == 3);
    printf("VP9-%d mode=%s frames=%u hidden=%u same-object=%u payload-alloc=%u reserve-alloc=%u "
           "remap-alloc=%u\n",
           ten ? 2 : 0,
           mode == Closed ? "normal"
           : mode == Open ? "open"
                          : "remap",
           state.frames, state.hidden, state.done, state.allocations, state.extensions,
           state.snapshots);
    fflush(stdout);
    const bool candidate = !legacy;
    assert(state.allocations == (!candidate || mode == Open ? count : 0));
    assert(state.extensions == (!candidate ? state.hidden : 0));
    assert(state.snapshots == (candidate && mode == Remap ? count : 0));
}
int main(int argc, char **argv) {
    unsigned count = options(argc, argv);
    for (auto ten : {false, true}) {
        decode(argv[1], ten, count, Closed);
        decode(argv[1], ten, 6, Remap);
        decode(argv[1], ten, 6, Open);
    }
}
