// SPDX-License-Identifier: MIT
#include "common.hpp"
struct Fixture {
    unsigned pitch = 0, frames = 0, copies = 0, starts = 0, ends = 0;
    unsigned stops = 0, length = 0, qindex = 0, rates = 0;
    int packet[4] = {-1, -1, -1, -1};
    bool queued[4] = {};
    unsigned packet_reads = 0;
    ino_t source = 0;
    bool input = false, result = false, mapping = false;
    bool fault = false;
    timeval timestamp{};
} state;
extern "C" int ioctl(int fd, unsigned long request, ...) noexcept {
    va_list args;
    va_start(args, request);
    auto *arg = va_arg(args, void *);
    va_end(args);
    assert(fd >= 0 && arg);
    const int c = capability(request, arg);
    if (c != 1)
        return c;
    if (request == DMA_BUF_IOCTL_SYNC) {
        auto flags = static_cast<dma_buf_sync *>(arg)->flags;
        (flags & DMA_BUF_SYNC_END ? state.ends : state.starts)++;
        if (state.mapping) {
            assert(flags == DMA_BUF_SYNC_RW);
            state.source = inode(fd);
        }
        return 0;
    }
    if (request == VIDIOC_S_PARM) {
        auto &p = *static_cast<v4l2_streamparm *>(arg);
        auto &rate = p.type == capture ? p.parm.capture.timeperframe : p.parm.output.timeperframe;
        assert(rate.denominator == 60 * rate.numerator && rate.numerator);
        ++state.rates;
        return 0;
    }
    if (request == VIDIOC_S_FMT) {
        auto &fmt = *static_cast<v4l2_format *>(arg);
        auto &m = fmt.fmt.pix_mp;
        if (fmt.type == output && m.width == width) {
            state.pitch = m.pixelformat == V4L2_PIX_FMT_P010 ? 7680 : 3840;
            m.num_planes = 1;
            m.height = rows;
            m.plane_fmt[0].bytesperline = state.pitch;
            m.plane_fmt[0].sizeimage = state.pitch * rows * 3 / 2;
        }
        return 0;
    }
    if (request == VIDIOC_STREAMOFF) {
        ++state.stops;
        return 0;
    }
    if (request == VIDIOC_EXPBUF) {
        auto &e = *static_cast<v4l2_exportbuffer *>(arg);
        assert(e.type == capture && e.index < 4 && e.flags == (O_CLOEXEC | O_RDWR));
        assert(!e.plane && state.packet[e.index] == -1);
        e.fd = state.packet[e.index] = backing(block);
        return 0;
    }
    if (request == VIDIOC_S_SELECTION || request == VIDIOC_S_CTRL || request == VIDIOC_S_PARM ||
        request == VIDIOC_REQBUFS || request == VIDIOC_STREAMON)
        return 0;
    auto &q = *static_cast<v4l2_buffer *>(arg);
    auto &plane = q.m.planes[0];
    if (request == VIDIOC_QUERYBUF) {
        assert(q.type == capture && q.index < 4);
        plane.length = block;
        plane.m.mem_offset = block * q.index;
        return 0;
    }
    if (request == VIDIOC_QBUF) {
        if (q.type == output) {
            assert(q.memory == V4L2_MEMORY_DMABUF && plane.m.fd >= 0);
            assert(plane.length == state.pitch * rows * 3 / 2 && plane.bytesused == plane.length);
            uint8_t first = 0, last = 0;
            assert(pread(plane.m.fd, &first, 1, 0) == 1 && first == uint8_t(0x65 + state.frames));
            const off_t uv = state.pitch * (rows + height / 2) - 1;
            assert(pread(plane.m.fd, &last, 1, uv) == 1 && last == uint8_t(0xfa - state.frames));
            // The fd can change after promotion. Compare the backing recorded
            // on the current VA map, independently of driver tracing.
            assert(state.source);
            state.copies += inode(plane.m.fd) != state.source;
            state.qindex = q.index;
            state.timestamp = q.timestamp;
            state.input = state.result = true;
            ++state.frames;
        } else {
            // Reuse overwrites CAPTURE immediately. A VA reader must still
            // see the previous segment after this point.
            assert(q.type == capture && q.index < 4 && !state.queued[q.index]);
            state.queued[q.index] = true;
            const int target = state.packet[q.index];
            uint8_t overwrite = 0;
            assert(pwrite(target < 0 ? fd : target, &overwrite, 1,
                          (target < 0 ? block * q.index : 0) + 9) == 1);
        }
        return 0;
    }
    assert(request == VIDIOC_DQBUF);
    if (q.type == output && state.input) {
        state.input = false;
        q.index = state.qindex;
        return 0;
    }
    if (q.type == capture && state.result) {
        state.result = false;
        // Rotate the returned index so a fixed pointer cannot pass.
        q.index = state.frames % 4;
        assert(state.queued[q.index]);
        state.queued[q.index] = false;
        q.timestamp = state.timestamp;
        if (state.fault)
            q.flags = V4L2_BUF_FLAG_ERROR;
        plane.data_offset = 9;
        plane.bytesused = plane.data_offset + state.length;
        const std::vector<uint8_t> bytes(state.length, uint8_t(state.frames));
        const int target = state.packet[q.index];
        assert(pwrite(target < 0 ? fd : target, bytes.data(), bytes.size(),
                      (target < 0 ? block * q.index : 0) + plane.data_offset) ==
               ssize_t(bytes.size()));
        return 0;
    }
    errno = EAGAIN;
    return -1;
}
static void encode(const char *so, bool ten, unsigned count, unsigned pool, bool force, bool fault,
                   bool overflow) {
    state = {};
    wc = coherent = 0;
    state.fault = fault;
    if (force)
        assert(!setenv("IRIS_VAAPI_COPY", "cpu", 1));
    else
        assert(!unsetenv("IRIS_VAAPI_COPY"));
    Display d(so, 4 * block);
    auto &v = d.v;
    auto *ctx = &d.ctx;
    VAConfigAttrib attr{VAConfigAttribRateControl, VA_RC_CQP};
    VAConfigID config;
    OK(v.vaCreateConfig(ctx, ten ? VAProfileHEVCMain10 : VAProfileH264High, VAEntrypointEncSlice,
                        &attr, 1, &config));
    VAContextID id;
    std::vector<VASurfaceID> ids(pool + 1);
    OK(v.vaCreateSurfaces2(ctx, ten ? VA_RT_FORMAT_YUV420_10 : VA_RT_FORMAT_YUV420, width, height,
                           ids.data(), ids.size(), nullptr, 0));
    OK(v.vaCreateContext(ctx, config, width, height, VA_PROGRESSIVE, &ids.back(), 1, &id));
    VABufferID coded;
    OK(v.vaCreateBuffer(ctx, id, VAEncCodedBufferType, overflow ? 32 : 8 * 1024 * 1024, 1, nullptr,
                        &coded));
    VABufferID params[3];
    auto make = [&](unsigned i, VABufferType type, auto &value) {
        OK(v.vaCreateBuffer(ctx, id, type, sizeof(value), 1, &value, &params[i]));
    };
    auto submit = [&](auto &seq, auto &p, auto &slice) {
        p.pic_fields.bits.idr_pic_flag = p.pic_fields.bits.reference_pic_flag = 1;
        p.pic_init_qp = 27;
        p.coded_buf = coded;
        slice.slice_type = 2;
        make(0, VAEncSequenceParameterBufferType, seq);
        make(1, VAEncPictureParameterBufferType, p);
        make(2, VAEncSliceParameterBufferType, slice);
    };
    if (ten) {
        VAEncSequenceParameterBufferHEVC seq{};
        VAEncPictureParameterBufferHEVC p{};
        VAEncSliceParameterBufferHEVC slice{};
        seq.general_profile_idc = 2;
        seq.general_level_idc = 153;
        seq.seq_fields.bits.chroma_format_idc = 1;
        seq.seq_fields.bits.bit_depth_luma_minus8 = seq.seq_fields.bits.bit_depth_chroma_minus8 = 2;
        seq.pic_width_in_luma_samples = width;
        seq.pic_height_in_luma_samples = height;
        seq.vui_parameters_present_flag = seq.vui_fields.bits.vui_timing_info_present_flag = 1;
        seq.vui_time_scale = 60;
        seq.vui_num_units_in_tick = 1;
        p.pic_fields.bits.coding_type = 1;
        p.decoded_curr_pic.picture_id = ids.back();
        slice.num_ctu_in_slice = (width / 8) * (height / 8);
        submit(seq, p, slice);
    } else {
        VAEncSequenceParameterBufferH264 seq{};
        VAEncPictureParameterBufferH264 p{};
        VAEncSliceParameterBufferH264 slice{};
        seq.level_idc = 52;
        seq.picture_width_in_mbs = width / 16;
        seq.picture_height_in_mbs = height / 16;
        seq.seq_fields.bits.chroma_format_idc = seq.seq_fields.bits.frame_mbs_only_flag = 1;
        seq.vui_parameters_present_flag = seq.vui_fields.bits.timing_info_present_flag = 1;
        seq.time_scale = 120;
        seq.num_units_in_tick = 1;
        p.CurrPic.picture_id = ids.back();
        slice.num_macroblocks = (width / 16) * (height / 16);
        submit(seq, p, slice);
    }
    for (unsigned i = 0; i < count; ++i) {
        VASurfaceID surf = ids[i % pool];
        VAImage image{};
        OK(v.vaDeriveImage(ctx, surf, &image));
        assert(image.pitches[0] == (ten ? 7680u : 3840u) &&
               image.offsets[1] == image.pitches[0] * rows);
        void *mapped = nullptr;
        state.mapping = true;
        state.source = 0;
        OK(v.vaMapBuffer(ctx, image.buf, &mapped));
        state.mapping = false;
        auto data = static_cast<uint8_t *>(mapped);
        data[0] = uint8_t(0x65 + i);
        data[image.offsets[1] + image.pitches[1] * (height / 2) - 1] = uint8_t(0xfa - i);
        OK(v.vaUnmapBuffer(ctx, image.buf));
        OK(v.vaDestroyImage(ctx, image.image_id));
        unsigned lengths[] = {129, 3921, 37, 65526};
        state.length = lengths[i % 4];
        OK(v.vaBeginPicture(ctx, id, surf));
        OK(v.vaRenderPicture(ctx, id, params, 3));
        OK(v.vaEndPicture(ctx, id));
        auto ret = v.vaSyncBuffer(ctx, coded, VA_TIMEOUT_INFINITE);
        if (fault || overflow) {
            const auto expected =
                fault ? VA_STATUS_ERROR_ENCODING_ERROR : VA_STATUS_ERROR_NOT_ENOUGH_BUFFER;
            assert(ret == expected && state.stops == 2);
            assert(v.vaMapBuffer(ctx, coded, &mapped) != VA_STATUS_SUCCESS);
            break;
        }
        OK(ret);
        OK(v.vaMapBuffer(ctx, coded, &mapped));
        auto segment = static_cast<VACodedBufferSegment *>(mapped);
        assert(segment->size == state.length && !segment->status && !segment->next);
        auto bytes = static_cast<uint8_t *>(segment->buf);
        assert(std::all_of(bytes, bytes + state.length,
                           [](uint8_t b) { return b == uint8_t(state.frames); }));
        if (std::getenv("UKE_TEST_CODED_CAPTURE") && !force) {
            const auto slot = state.frames % 4;
            assert(!state.queued[slot] && state.packet[slot] >= 0);
            // Prove the mapped VA payload aliases this exact slot and offset.
            // This is a simulated memfd fixture, never real VPU memory.
            uint8_t marker = uint8_t(state.frames ^ 0xff);
            assert(pwrite(state.packet[slot], &marker, 1, state.length + 8) == 1);
            assert(bytes[state.length - 1] == marker);
            ++state.packet_reads;
        }
        OK(v.vaUnmapBuffer(ctx, coded));
        OK(v.vaSyncSurface(ctx, surf));
    }
    assert(state.frames == count && state.rates == 2);
    if (std::getenv("UKE_TEST_CODED_CAPTURE"))
        assert(state.packet_reads == (force || fault || overflow ? 0 : count));
    for (auto p : params)
        OK(v.vaDestroyBuffer(ctx, p));
    OK(v.vaDestroyBuffer(ctx, coded));
    OK(v.vaDestroyContext(ctx, id));
    OK(v.vaDestroySurfaces(ctx, ids.data(), ids.size()));
    OK(v.vaDestroyConfig(ctx, config));
    assert(state.stops == 2 && state.starts == state.ends);
    for (int fd : state.packet)
        assert(fd < 0 || (fcntl(fd, F_GETFD) == -1 && errno == EBADF));
    if (state.packet_reads)
        printf("direct coded packet aliases=%u\n", state.packet_reads);
    auto expected = force ? count : !legacy ? 0u : std::min(2 * pool, count);
    printf("%s pool=%u frames=%u mode=%s direct=%u staged=%u starts=%u ends=%u WC=%u coherent=%u\n",
           ten ? "P010" : "NV12", pool, count,
           force      ? "cpu"
           : fault    ? "capture-error"
           : overflow ? "overflow"
                      : "auto",
           state.frames - state.copies, state.copies, state.starts, state.ends, wc, coherent);
    fflush(stdout);
    assert(state.copies == expected);
}
int main(int argc, char **argv) {
    unsigned count = options(argc, argv);
    for (auto ten : {false, true}) {
        encode(argv[1], ten, count, ten ? 4 : 5, false, false, false);
        encode(argv[1], ten, 3, 1, true, false, false);
        encode(argv[1], ten, 1, 1, false, true, false);
        encode(argv[1], ten, 1, 1, false, false, true);
    }
}
