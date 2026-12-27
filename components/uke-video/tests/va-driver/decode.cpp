// SPDX-License-Identifier: MIT
#include "common.hpp"
#include <new>
#include <array>

constexpr unsigned slot = 2 * block, payload = 65539, prefix = 41, suffix = 7, pool = 6;
struct Fixture {
    unsigned frames = 0, done = 0, stops = 0, pitch = 0, output_index = 0, capture_index = 0;
    unsigned hidden = 0, bytes = 0, allocations = 0, extensions = 0, snapshots = 0, starts = 0;
    int fd = -1;
    bool input = false, destination = false, event = false, watch = false;
    timeval timestamp{};
    std::array<uint8_t, payload + 11> expected{}, result{};
    ino_t target = 0;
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
    assert(fd >= 0 && arg);
    int c = capability(request, arg);
    if (c != 1)
        return c;
    if (request == VIDIOC_S_FMT || request == VIDIOC_G_FMT) {
        auto &f = *static_cast<v4l2_format *>(arg);
        auto &m = f.fmt.pix_mp;
        if (f.type == capture && m.width != 128) {
            m.width = width;
            m.height = rows;
            m.num_planes = 1;
            m.plane_fmt[0].bytesperline = state.pitch;
            m.plane_fmt[0].sizeimage = state.pitch * rows * 3 / 2;
        }
        return 0;
    }
    if (request == VIDIOC_SUBSCRIBE_EVENT || request == VIDIOC_S_CTRL || request == VIDIOC_STREAMON)
        return 0;
    if (request == VIDIOC_STREAMOFF) {
        ++state.stops;
        return 0;
    }
    if (request == VIDIOC_G_CTRL) {
        auto &v = *static_cast<v4l2_control *>(arg);
        v.value = 8;
        return 0;
    }
    if (request == VIDIOC_REQBUFS) {
        auto &r = *static_cast<v4l2_requestbuffers *>(arg);
        if (r.type == output)
            assert(r.memory == V4L2_MEMORY_MMAP && r.count == 4);
        else
            assert(r.type == capture && r.memory == V4L2_MEMORY_DMABUF && r.count >= 8);
        return 0;
    }
    if (request == VIDIOC_DQEVENT) {
        if (state.event) {
            state.event = false;
            static_cast<v4l2_event *>(arg)->type = V4L2_EVENT_SOURCE_CHANGE;
            return 0;
        }
        errno = EAGAIN;
        return -1;
    }
    if (request == DMA_BUF_IOCTL_SYNC) {
        ++state.starts;
        return 0;
    }
    assert(request == VIDIOC_QBUF || request == VIDIOC_DQBUF || request == VIDIOC_QUERYBUF);
    auto &q = *static_cast<v4l2_buffer *>(arg);
    auto &p = q.m.planes[0];
    if (request == VIDIOC_QUERYBUF) {
        assert(q.type == output && q.index < 4);
        p.length = slot;
        p.m.mem_offset = q.index * slot;
        return 0;
    }
    if (request == VIDIOC_QBUF) {
        if (q.type == output) {
            assert(!state.input && p.length == slot && p.bytesused == state.bytes);
            assert(pread(fd, state.result.data(), state.bytes, q.index * slot) == state.bytes);
            assert(!memcmp(state.result.data(), state.expected.data(), state.bytes));
            assert(!q.timestamp.tv_sec && q.timestamp.tv_usec == state.frames + 1);
            state.event = !state.frames++;
            state.timestamp = q.timestamp;
            state.input = true;
            state.output_index = q.index;
        } else {
            assert(!state.destination && q.type == capture && q.memory == V4L2_MEMORY_DMABUF);
            assert(inode(p.m.fd) == state.target && p.length == state.pitch * rows * 3 / 2);
            state.destination = true;
            state.capture_index = q.index;
            state.fd = p.m.fd;
        }
        return 0;
    }
    if (q.type == output && state.input) {
        state.input = false;
        q.timestamp = state.timestamp;
        q.index = state.output_index;
        return 0;
    }
    if (q.type == capture && state.destination && state.done < state.frames) {
        assert(q.memory == V4L2_MEMORY_DMABUF);
        q.index = state.capture_index;
        p.m.fd = state.fd;
        p.bytesused = state.pitch * rows * 3 / 2;
        q.timestamp = state.timestamp;
        assert(pwrite(state.fd, &state.frames, sizeof(state.frames), 0) == sizeof(state.frames));
        state.destination = false;
        ++state.done;
        return 0;
    }
    errno = EAGAIN;
    return -1;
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
    assert(state.frames == count && state.done == count && state.stops == 2 && !state.starts);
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
