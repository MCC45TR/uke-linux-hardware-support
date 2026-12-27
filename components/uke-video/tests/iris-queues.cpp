// SPDX-License-Identifier: MIT
// Exercise the real VA entry points and encoder queue against memory-backed
// descriptors. No device, firmware or timing claim is made by this fixture.
#include "backend.cpp"
#include <cassert>
#include <cstdarg>
#include <linux/videodev2.h>
#include <sys/mman.h>

using namespace irisva;
namespace {
constexpr unsigned width = 3840, height = 2160, rows = 2176;
constexpr unsigned output = V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE;
constexpr unsigned capture = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
constexpr unsigned block = 65536;
enum class Packet {
    Normal, Force, Unsupported, SmallQueue, Overflow, Fault, Bounds,
    StartError, EndError, RequeueError, Retain, Duplicate,
    NoMap, ExportError, Retry, BadOffset, BadPlanes
};
struct Fixture {
    unsigned pitch = 0, frames = 0, copies = 0, calls = 0;
    unsigned stops = 0, length = 0;
    int exported[4] = {-1, -1, -1, -1};
    bool queued[4] = {};
    bool active[4] = {};
    unsigned starts = 0, ends = 0;
    unsigned retries = 0;
    int unmappable = -1;
    bool injected = false;
    Packet test = Packet::Normal;
    int source = -1;
    bool coherent = true, refuse = false, input = false, result = false;
    bool defer_input = false;
    timeval timestamp{};
} state;

int backing(size_t size) {
    const int fd = memfd_create("iris-host-test", MFD_CLOEXEC);
    assert(fd >= 0 && !ftruncate(fd, size));
    return fd;
}
} // namespace

extern "C" int irisva_msm_allocate(int, uint64_t size, int *coherent) {
    ++state.calls;
    if (state.refuse) {
        errno = ENOMEM;
        return -1;
    }
    *coherent = state.coherent;
    return backing(size);
}

extern "C" int irisva_msm_allocate_wc(int, uint64_t size) {
    ++state.calls;
    return backing(size);
}

extern "C" int __wrap_ioctl(int fd, unsigned long request, ...) {
    va_list args;
    va_start(args, request);
    auto *arg = va_arg(args, void *);
    va_end(args);
    assert(fd >= 0 && arg);
    if (request == DMA_BUF_IOCTL_SYNC) {
        for (unsigned i = 0; i < 4; ++i) {
            if (fd != state.exported[i])
                continue;
            const auto flags = static_cast<dma_buf_sync *>(arg)->flags;
            const bool end = flags & DMA_BUF_SYNC_END;
            assert(flags == (DMA_BUF_SYNC_RW | (end ? DMA_BUF_SYNC_END : DMA_BUF_SYNC_START)));
            assert(!state.queued[i] && state.active[i] == end);
            if (state.test == Packet::Retry && state.retries < 4 &&
                end == (state.retries >= 2)) {
                errno = (state.retries++ & 1) ? EAGAIN : EINTR;
                return -1;
            }
            if (!state.injected && state.test == (end ? Packet::EndError : Packet::StartError)) {
                state.injected = true;
                errno = EIO;
                return -1;
            }
            state.active[i] = !end;
            ++(end ? state.ends : state.starts);
        }
        return 0;
    }
    if (request == VIDIOC_S_FMT) {
        auto &fmt = *static_cast<v4l2_format *>(arg);
        auto &m = fmt.fmt.pix_mp;
        if (fmt.type == output) {
            state.pitch = m.pixelformat == V4L2_PIX_FMT_P010 ? 7680 : 3840;
            m.num_planes = 1;
            m.height = rows;
            m.plane_fmt[0].bytesperline = state.pitch;
            m.plane_fmt[0].sizeimage = state.pitch * rows * 3 / 2;
        }
        return 0;
    }
    if (request == VIDIOC_QUERYCTRL) {
        errno = EINVAL;
        return -1;
    }
    if (request == VIDIOC_STREAMOFF) {
        ++state.stops;
        return 0;
    }
    if (request == VIDIOC_EXPBUF) {
        auto &e = *static_cast<v4l2_exportbuffer *>(arg);
        assert(e.type == capture && e.index < 4 && !e.plane);
        assert(e.flags == (O_CLOEXEC | O_RDWR) && state.exported[e.index] < 0);
        if (state.test == Packet::Unsupported) {
            errno = EINVAL;
            return -1;
        }
        if (state.test == Packet::ExportError && e.index == 1) {
            errno = EMFILE;
            return -1;
        }
        if (state.test == Packet::NoMap) {
            e.fd = state.unmappable = open("/dev/null", O_RDWR | O_CLOEXEC);
            assert(e.fd >= 0);
            return 0;
        }
        e.fd = state.exported[e.index] = backing(block);
        return 0;
    }
    if (request == VIDIOC_REQBUFS) {
        auto &req = *static_cast<v4l2_requestbuffers *>(arg);
        assert(req.count == 4);
        if (req.type == capture && state.test == Packet::SmallQueue)
            req.count = 3;
        return 0;
    }
    if (request == VIDIOC_S_SELECTION || request == VIDIOC_S_CTRL ||
        request == VIDIOC_S_PARM || request == VIDIOC_STREAMON)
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
            assert(pread(plane.m.fd, &first, 1, 0) == 1 && first == 0x65);
            const off_t uv = state.pitch * (rows + height / 2) - 1;
            assert(pread(plane.m.fd, &last, 1, uv) == 1 && last == 0xfa);
            state.copies += plane.m.fd != state.source;
            state.timestamp = q.timestamp;
            state.input = state.result = true;
            ++state.frames;
        } else {
            // Reuse overwrites CAPTURE immediately. A VA reader must still
            // see the previous segment after this point.
            assert(q.type == capture && q.index < 4 && !state.queued[q.index]);
            assert(!state.active[q.index] && !state.stops);
            if (state.frames && state.test == Packet::RequeueError) {
                state.injected = true;
                errno = EIO;
                return -1;
            }
            state.queued[q.index] = true;
            const int packet = state.exported[q.index];
            uint8_t overwrite = 0;
            assert(pwrite(packet < 0 ? fd : packet, &overwrite, 1,
                          (packet < 0 ? block * q.index : 0) + 9) == 1);
        }
        return 0;
    }
    assert(request == VIDIOC_DQBUF);
    if (q.type == output && state.input && !state.defer_input) {
        state.input = false;
        q.index = 0;
        return 0;
    }
    if (q.type == capture && state.result) {
        state.result = false;
        if (state.frames == 2 && state.test == Packet::Duplicate) {
            assert(!state.queued[0] && state.active[0]);
            q.index = 0;
            q.timestamp = state.timestamp;
            plane.bytesused = state.length;
            return 0;
        }
        unsigned slot = 0;
        while (slot < 4 && !state.queued[slot])
            ++slot;
        assert(slot < 4);
        state.queued[slot] = false;
        q.index = slot;
        q.timestamp = state.timestamp;
        if (state.test == Packet::Fault)
            q.flags = V4L2_BUF_FLAG_ERROR;
        plane.data_offset = 9;
        plane.bytesused = plane.data_offset + state.length;
        if (state.test == Packet::Bounds) {
            plane.bytesused = block + 1;
            return 0;
        }
        if (state.test == Packet::BadOffset) {
            plane.data_offset = plane.bytesused + 1;
            return 0;
        }
        if (state.test == Packet::BadPlanes)
            q.length = 0;
        const std::vector<uint8_t> bytes(state.length, uint8_t(state.frames));
        const int packet = state.exported[slot];
        assert(pwrite(packet < 0 ? fd : packet, bytes.data(), bytes.size(),
                      (packet < 0 ? block * slot : 0) + plane.data_offset) ==
               ssize_t(bytes.size()));
        return 0;
    }
    errno = EAGAIN;
    return -1;
}

static void encode(bool ten, Packet test) {
    state = {};
    state.test = test;
    const bool force = test == Packet::Force;
    const bool overflow = test == Packet::Overflow;
    const bool fault = test == Packet::Fault || test == Packet::Bounds ||
                       test == Packet::BadOffset || test == Packet::BadPlanes ||
                       test == Packet::StartError;
    const bool release_error = test == Packet::EndError || test == Packet::RequeueError;
    state.defer_input = true;
    if (force)
        assert(!setenv("IRIS_VAAPI_COPY", "cpu", 1));
    else
        assert(!unsetenv("IRIS_VAAPI_COPY"));
    const int fd = backing(4 * block);
    Driver driver{};
    VADriverContext ctx{};
    drm_state drm{};
    drm.fd = fd;
    ctx.drm_state = &drm;
    ctx.pDriverData = &driver;
    auto c = std::make_shared<Context>();
    c->profile = ten ? VAProfileHEVCMain10 : VAProfileH264High;
    c->entrypoint = VAEntrypointEncSlice;
    driver.contexts[0] = c;
    VASurfaceID id;
    assert(!create_surfaces(&ctx, ten ? VA_RT_FORMAT_YUV420_10 : VA_RT_FORMAT_YUV420,
                            width, height, &id, 1, nullptr, 0));
    VAImage image{};
    assert(!derive_image(&ctx, id, &image));
    auto s = driver.surfaces.at(id);
    state.source = s->memory->fd;
    assert(image.pitches[0] == (ten ? 7680u : 3840u) && image.offsets[1] == image.pitches[0] * rows);
    void *mapped = nullptr;
    assert(!map_buffer(&ctx, image.buf, &mapped));
    auto data = static_cast<uint8_t *>(mapped);
    data[0] = 0x65;
    data[image.offsets[1] + image.pitches[1] * (height / 2) - 1] = 0xfa;
    assert(!unmap_buffer(&ctx, image.buf) && !destroy_image(&ctx, image.image_id));
    assert(!s->derived_images && !s->mapped_images);
    EncodeSettings settings{};
    EncodePicture picture{};
    settings.has_sequence = picture.has_params = true;
    settings.fps_num = 60;
    if (ten) {
        settings.hevc = true;
        auto &seq = settings.hevc_sequence;
        seq.general_profile_idc = 2;
        seq.general_level_idc = 153;
        seq.seq_fields.bits.chroma_format_idc = 1;
        seq.seq_fields.bits.bit_depth_luma_minus8 = seq.seq_fields.bits.bit_depth_chroma_minus8 = 2;
        seq.pic_width_in_luma_samples = width;
        seq.pic_height_in_luma_samples = height;
        auto &p = picture.hevc_params;
        p.pic_fields.bits.coding_type = 1;
        p.pic_fields.bits.idr_pic_flag = p.pic_fields.bits.reference_pic_flag = 1;
        p.pic_init_qp = 27;
        auto &slice = picture.hevc_slices.emplace_back();
        slice.slice_type = 2;
        slice.num_ctu_in_slice = (width / 8) * (height / 8);
    } else {
        auto &seq = settings.sequence;
        seq.level_idc = 52;
        seq.picture_width_in_mbs = width / 16;
        seq.picture_height_in_mbs = height / 16;
        seq.seq_fields.bits.chroma_format_idc = seq.seq_fields.bits.frame_mbs_only_flag = 1;
        auto &p = picture.params;
        p.pic_fields.bits.idr_pic_flag = p.pic_fields.bits.reference_pic_flag = 1;
        p.pic_init_qp = 27;
        auto &slice = picture.slices.emplace_back();
        slice.slice_type = 2;
        slice.num_macroblocks = (width / 16) * (height / 16);
    }
    std::shared_ptr<Encoder> encoder;
    try {
        encoder = std::make_shared<Encoder>("/proc/self/fd/" + std::to_string(fd), width, height,
                                            c->profile, settings, picture, fd,
                                            FrameSize{128, 128, 4096, 4096});
        assert(test != Packet::ExportError);
    } catch (const Error &e) {
        assert(test == Packet::ExportError && e.status == VA_STATUS_ERROR_ENCODING_ERROR);
        assert(state.exported[0] >= 0 && fcntl(state.exported[0], F_GETFD) == -1 && errno == EBADF);
        assert(!state.frames && !close(fd));
        return;
    }
    if (test == Packet::NoMap)
        assert(state.unmappable >= 0 && fcntl(state.unmappable, F_GETFD) == -1 && errno == EBADF);
    VABufferID bid;
    const unsigned limit = overflow ? 32 : 8 * 1024 * 1024;
    assert(!create_buffer(&ctx, 0, VAEncCodedBufferType, limit, 1, nullptr, &bid));
    auto coded = driver.buffers.at(bid);
    assert(coded->capacity() == limit && !coded->data.capacity());
    assert(!set_elements(&ctx, bid, 1));
    if (test == Packet::Retain || test == Packet::Duplicate) {
        // Hold two independent VA segments, the first still mapped, across
        // subsequent pictures. The third and fourth must not starve CAPTURE.
        state.defer_input = false;
        VABufferID ids[4] = {bid};
        coded.reset();
        state.length = 129;
        uint8_t *first = nullptr;
        unsigned complete = 0;
        for (unsigned i = 0; i < 4; ++i) {
            if (i)
                assert(!create_buffer(&ctx, 0, VAEncCodedBufferType, limit, 1, nullptr, &ids[i]));
            auto out = driver.buffers.at(ids[i]);
            state.source = s->memory->fd;
            s->encode_task = encoder->encode(settings, picture, s, out);
            s->encode_task->encoder = encoder;
            try {
                encoder->refresh();
                assert(!i || test != Packet::Duplicate);
            } catch (const Error &e) {
                assert(i == 1 && test == Packet::Duplicate &&
                       e.status == VA_STATUS_ERROR_ENCODING_ERROR);
                assert(!out->coded_ready && state.stops == 2);
                assert(!destroy_buffer(&ctx, ids[i]));
                break;
            }
            assert(!map_buffer(&ctx, ids[i], &mapped));
            auto segment = static_cast<VACodedBufferSegment *>(mapped);
            assert(segment->size == state.length && !segment->status && !segment->next);
            assert(bool(out->coded_capture) == (i < 2));
            assert(out->data.size() == (i < 2 ? 0 : state.length));
            assert(std::count(state.queued, state.queued + 4, true) >= 2);
            if (!i) {
                first = static_cast<uint8_t *>(segment->buf);
                try {
                    encoder->encode(settings, picture, s, out);
                    assert(false);
                } catch (const Error &e) {
                    assert(e.status == VA_STATUS_ERROR_SURFACE_BUSY);
                }
            } else {
                assert(!unmap_buffer(&ctx, ids[i]));
            }
            ++complete;
        }
        assert(complete == (test == Packet::Duplicate ? 1u : 4u));
        encoder.reset();
        assert(state.stops == 2 && !close(fd));
        assert(std::all_of(first, first + state.length, [](uint8_t b) { return b == 1; }));
        assert(!unmap_buffer(&ctx, ids[0]));
        for (unsigned i = 0; i < complete; ++i) {
            assert(!map_buffer(&ctx, ids[i], &mapped));
            auto segment = static_cast<VACodedBufferSegment *>(mapped);
            const auto *bytes = static_cast<uint8_t *>(segment->buf);
            assert(std::all_of(bytes, bytes + state.length, [i](uint8_t b) { return b == i+1; }));
            assert(!unmap_buffer(&ctx, ids[i]) && !destroy_buffer(&ctx, ids[i]));
        }
        assert(state.starts == complete && state.ends == complete);
        for (int exported : state.exported)
            assert(exported >= 0 && fcntl(exported, F_GETFD) == -1 && errno == EBADF);
        return;
    }
    for (unsigned n : {129u, 3921u, 37u}) {
        state.length = n;
        state.source = s->memory->fd;
        try {
            s->encode_task = encoder->encode(settings, picture, s, coded);
            s->encode_task->encoder = encoder;
            encoder->refresh();
            assert(!overflow && !fault);
            if (state.defer_input) {
                assert(!coded->coded_ready && s->encode_task->pending);
                state.defer_input = false;
                encoder->refresh();
            }
        } catch (const Error &e) {
            assert((overflow && e.status == VA_STATUS_ERROR_NOT_ENOUGH_BUFFER) ||
                   ((fault || release_error) && e.status == VA_STATUS_ERROR_ENCODING_ERROR));
            if (release_error)
                assert(state.injected && state.frames == 1);
            assert(!coded->coded_ready && state.stops == 2 && !s->encode_task->pending);
            break;
        }
        assert(!map_buffer(&ctx, bid, &mapped));
        auto segment = static_cast<VACodedBufferSegment *>(mapped);
        assert(segment->size == n && !segment->status && !segment->next);
        if (force || test == Packet::Unsupported || test == Packet::NoMap ||
            test == Packet::SmallQueue) {
            assert(coded->data.size() == n && coded->data.capacity() < limit);
        } else {
            assert(state.exported[0] >= 0 && !coded->data.capacity());
            assert(std::count(state.queued, state.queued + 4, true) == 3);
        }
        auto bytes = static_cast<uint8_t *>(segment->buf);
        assert(std::all_of(bytes, bytes + n, [](uint8_t b) { return b == state.frames; }));
        assert(!unmap_buffer(&ctx, bid));
    }
    assert(state.frames == ((overflow || fault || release_error) ? 1u : 3u));
    assert(state.copies == (force ? state.frames : 0));
    assert(!destroy_buffer(&ctx, bid));
    coded.reset();
    encoder.reset();
    assert(state.starts == state.ends);
    if (test == Packet::Retry)
        assert(state.retries == 4);
    assert(state.stops == 2 && !close(fd));
}

static void uploads(bool ten) {
    state = {};
    Driver driver{};
    VADriverContext ctx{};
    drm_state drm{};
    drm.fd = backing(block);
    ctx.drm_state = &drm;
    ctx.pDriverData = &driver;
    const unsigned format = ten ? VA_RT_FORMAT_YUV420_10 : VA_RT_FORMAT_YUV420;
    VASurfaceAttrib hint{};
    hint.flags = VA_SURFACE_ATTRIB_SETTABLE;
    hint.type = VASurfaceAttribUsageHint;
    hint.value.type = VAGenericValueTypeInteger;
    auto surface_for = [&](int usage, unsigned w) {
        hint.value.value.i = usage;
        VASurfaceID id;
        assert(!create_surfaces(&ctx, format, w, height, &id, 1, &hint, 1));
        return id;
    };
    const int encoder = VA_SURFACE_ATTRIB_USAGE_HINT_ENCODER;
    for (int usage : {VA_SURFACE_ATTRIB_USAGE_HINT_DECODER, VA_SURFACE_ATTRIB_USAGE_HINT_DISPLAY,
                      VA_SURFACE_ATTRIB_USAGE_HINT_VPP_READ, VA_SURFACE_ATTRIB_USAGE_HINT_VPP_WRITE,
                      VA_SURFACE_ATTRIB_USAGE_HINT_EXPORT}) {
        auto id = surface_for(usage | encoder, width);
        assert(!private_upload_eligible(*driver.surfaces.at(id)));
    }
    assert(!private_upload_eligible(*driver.surfaces.at(surface_for(encoder, width - 2))));
    auto id = surface_for(encoder, width);
    auto s = driver.surfaces.at(id);
    assert(private_upload_eligible(*s));
    VAImage image{};
    state.refuse = true;
    assert(derive_image(&ctx, id, &image) == VA_STATUS_ERROR_ALLOCATION_FAILED);
    assert(!s->memory && !s->derived_images && state.calls == 1);
    state.refuse = false;
    state.coherent = false;
    assert(!derive_image(&ctx, id, &image));
    assert(s->memory->origin == MemoryOrigin::MsmWriteCombined);
    assert(!destroy_image(&ctx, image.image_id));
    state.coherent = true;
    id = surface_for(encoder, width);
    s = driver.surfaces.at(id);
    VAImage upload = create_image(driver, ten ? VA_FOURCC_P010 : VA_FOURCC_I420, width, height);
    auto &src = driver.buffers.at(upload.buf)->data;
    src[0] = 0x13;
    src[upload.offsets[1]] = 0x45;
    src[ten ? upload.offsets[1] + 1 : upload.offsets[2]] = 0x98;
    assert(!put_image(&ctx, id, upload.image_id, 0, 0, width, height, 0, 0, width, height));
    assert(s->memory->origin == MemoryOrigin::MsmCoherent && !s->derived_images);
    auto verify = [&] {
        const auto *pixels = s->memory->map();
        const auto uv = rows * s->memory->stride;
        assert(pixels[0] == 0x13 && pixels[uv] == 0x45 && pixels[uv + 1] == 0x98);
    };
    verify();
    VADRMPRIMESurfaceDescriptor desc{};
    assert(!export_surface(&ctx, id, VA_SURFACE_ATTRIB_MEM_TYPE_DRM_PRIME_2,
                           VA_EXPORT_SURFACE_READ_ONLY, &desc));
    assert(s->persistent_export && s->memory->origin == MemoryOrigin::MsmWriteCombined);
    assert(desc.num_objects == 1 && !close(desc.objects[0].fd));
    verify();
    assert(!destroy_image(&ctx, upload.image_id) && !close(drm.fd));
}

static void render_slices() {
    Driver driver{};
    VADriverContext ctx{};
    ctx.pDriverData = &driver;
    auto c = std::make_shared<Context>();
    c->profile = VAProfileVP9Profile2;
    driver.contexts[0] = c;
    std::vector<uint8_t> frame(1024, 0x77);
    VABufferID id;
    assert(!create_buffer(&ctx, 0, VASliceDataBufferType, frame.size(), 1, frame.data(), &id));
    frame[7] = 0;
    const auto b = driver.buffers.at(id);
    auto &p = c->vp9_picture;
    VASliceParameterBufferVP9 param{};
    param.slice_data_offset = 7;
    param.slice_data_size = 900;
    param.slice_data_flag = VA_SLICE_DATA_FLAG_ALL;
    p.pending_slices.push_back(param);
    render_buffer(p, b);
    assert(p.slices[0].data() == b->vp9_data->data() + 7);
    void *writer = nullptr;
    assert(!map_buffer(&ctx, id, &writer));
    static_cast<uint8_t *>(writer)[7] = 0x11;
    assert(p.slices[0][0] == 0x77);
    p.pending_slices.push_back(param);
    render_buffer(p, b);
    static_cast<uint8_t *>(writer)[7] = 0x33;
    assert(!unmap_buffer(&ctx, id) && !destroy_buffer(&ctx, id));
    assert(p.slices[1][0] == 0x11);
    // AVC and HEVC preserve the old three- and four-byte Annex B behaviour.
    for (unsigned prefix : {0u, 3u, 4u}) {
        Buffer raw{};
        raw.type = VASliceDataBufferType;
        raw.data.assign(18, 0x6a);
        if (prefix) {
            std::fill_n(raw.data.begin() + 4, prefix - 1, 0);
            raw.data[4 + prefix - 1] = 1;
        }
        auto check = [&](auto &pic) {
            auto &slice = pic.pending_slices.emplace_back();
            slice.slice_data_flag = VA_SLICE_DATA_FLAG_ALL;
            slice.slice_data_offset = 4;
            slice.slice_data_size = 11;
            render_buffer(pic, std::make_shared<Buffer>(raw));
            assert(pic.slices.back().bytes == std::vector<uint8_t>(11 - prefix, 0x6a));
        };
        check(c->picture);
        check(c->hevc_picture);
    }
}

int main() {
    assert(!unsetenv("IRIS_VAAPI_COPY"));
    render_slices();
    for (bool ten : {false, true}) {
        uploads(ten);
        for (auto test : {Packet::Normal, Packet::Force, Packet::Unsupported, Packet::SmallQueue,
                          Packet::Overflow, Packet::Fault, Packet::Bounds, Packet::StartError,
                          Packet::EndError, Packet::RequeueError, Packet::Retain, Packet::Duplicate,
                          Packet::NoMap, Packet::ExportError, Packet::Retry,
                          Packet::BadOffset, Packet::BadPlanes})
            encode(ten, test);
    }
    puts("NV12 AVC and P010 Main10 queue ownership, byte ranges, fallback and failures passed");
    puts("34 coded-buffer cases passed including retained maps, backpressure and shutdown");
}
