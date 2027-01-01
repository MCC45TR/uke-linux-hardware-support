// SPDX-License-Identifier: MIT
// Exercise the real stateful decoder, ownership and fallback paths with
// memory-backed V4L2 queues. No device, firmware or performance dependency.
#include "internal.hpp"
#include <cassert>
#include <cstdarg>
#include <fcntl.h>
#include <linux/dma-buf.h>
#include <linux/videodev2.h>
#include <sys/mman.h>
#include <unistd.h>
#ifdef NDEBUG
#error This fixture needs assertions
#endif

using namespace irisva;
namespace {
constexpr unsigned h = 2160, slot = 65536;
unsigned w = 3840, rows = 2176;
bool input_first = false;
constexpr unsigned out = V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE;
constexpr unsigned cap = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
enum class Fault {
    None, Delay, Unreadable, Layout, Refused, Slots, Enqueue, Override, Private, Pitch,
    Timestamp, Index, Fd, Used, Offset, Length, Error, Last, Input, Change, Submit, LateCapture
};
struct Device {
    unsigned pitch = 0, bytes = 0, frames = 0, completed = 0, exported = 0;
    unsigned capture = 0, output = 0, starts = 0, stops = 0, copies = 0;
    unsigned queries = 0, attempts = 0, released = 0, touches = 0, temporary = 0;
    bool dmabuf = false, event = false, source = false, queued = false, defer = false;
    int destination = -1, expected = -1;
    timeval stamp{};
    Fault fault = Fault::None;
} dev;

int backing(size_t bytes) {
    int fd = memfd_create("iris-capture", MFD_CLOEXEC);
    assert(fd >= 0 && !ftruncate(fd, bytes));
    return fd;
}
int fail(int error) {
    errno = error;
    return -1;
}
void mark(int fd, unsigned pitch, unsigned frame) {
    const off_t uv = off_t(pitch) * rows;
    assert(pwrite(fd, &frame, sizeof(frame), 0) == sizeof(frame));
    assert(pwrite(fd, &frame, sizeof(frame), uv) == sizeof(frame));
}
void verify(const Surface &s, unsigned frame) {
    const auto &m = *s.memory;
    for (off_t pos : {off_t(0), off_t(m.stride) * m.storage_height}) {
        unsigned value = 0;
        assert(pread(m.fd, &value, sizeof(value), pos) == sizeof(value) && value == frame);
    }
    assert(!s.pending && s.status == VA_STATUS_SUCCESS && s.token == frame);
}
} // namespace

namespace irisva {
struct VideoActivity::Impl {};
VideoActivity::VideoActivity(unsigned, unsigned) {}
VideoActivity::~VideoActivity() = default;
void VideoActivity::touch() noexcept { ++dev.touches; }
} // namespace irisva
extern "C" int irisva_msm_allocate_wc(int, uint64_t size) {
    ++dev.temporary;
    return backing(size);
}
extern "C" int __wrap_ioctl(int, unsigned long request, ...) {
    va_list args;
    va_start(args, request);
    void *arg = va_arg(args, void *);
    va_end(args);
    const auto fault = dev.fault;
    if (request == VIDIOC_SUBSCRIBE_EVENT || request == VIDIOC_S_CTRL)
        return 0;
    if (request == VIDIOC_G_CTRL) {
        auto &ctrl = *static_cast<v4l2_control *>(arg);
        if (ctrl.id == V4L2_CID_MIN_BUFFERS_FOR_CAPTURE) {
            ctrl.value = 8;
            return 0;
        }
        ++dev.queries;
        assert(ctrl.id == V4L2_CID_MPEG_VIDEO_DEC_DISPLAY_DELAY_ENABLE ||
               ctrl.id == V4L2_CID_MPEG_VIDEO_DEC_DISPLAY_DELAY);
        if (fault == Fault::Unreadable)
            return fail(EINVAL);
        ctrl.value = ctrl.id == V4L2_CID_MPEG_VIDEO_DEC_DISPLAY_DELAY_ENABLE ?
                         1 : int(fault == Fault::Delay);
        return 0;
    }
    if (request == VIDIOC_S_FMT || request == VIDIOC_G_FMT) {
        auto &fmt = *static_cast<v4l2_format *>(arg);
        if (fmt.type == cap) {
            auto &p = fmt.fmt.pix_mp;
            p.width = w;
            p.height = rows;
            p.num_planes = 1;
            p.plane_fmt[0].bytesperline = dev.pitch;
            p.plane_fmt[0].sizeimage = dev.bytes + (fault == Fault::Layout ? 4096 : 0);
        }
        return 0;
    }
    if (request == VIDIOC_REQBUFS) {
        auto &r = *static_cast<v4l2_requestbuffers *>(arg);
        if (r.type == out)
            assert(r.memory == V4L2_MEMORY_MMAP && r.count == 4);
        else if (r.memory == V4L2_MEMORY_DMABUF) {
            if (!r.count) {
                ++dev.released;
                dev.dmabuf = false;
                return 0;
            }
            ++dev.attempts;
            if (fault == Fault::Refused)
                return fail(EINVAL);
            if (fault == Fault::Slots)
                r.count = 7;
            dev.dmabuf = true;
        } else {
            assert(!dev.dmabuf && r.memory == V4L2_MEMORY_MMAP && r.count == 32);
        }
        return 0;
    }
    if (request == VIDIOC_EXPBUF) {
        auto &e = *static_cast<v4l2_exportbuffer *>(arg);
        assert(!dev.dmabuf && e.type == cap);
        ++dev.exported;
        e.fd = backing(dev.bytes + 4096);
        if (!e.index)
            dev.destination = e.fd;
        return 0;
    }
    if (request == VIDIOC_STREAMON || request == VIDIOC_STREAMOFF) {
        if (request == VIDIOC_STREAMON)
            ++dev.starts;
        else {
            ++dev.stops;
            if (dev.dmabuf && dev.queued && dev.destination >= 0)
                assert(fcntl(dev.destination, F_GETFD) >= 0);
        }
        return 0;
    }
    if (request == VIDIOC_DQEVENT) {
        if (!dev.event)
            return fail(EAGAIN);
        dev.event = false;
        static_cast<v4l2_event *>(arg)->type = V4L2_EVENT_SOURCE_CHANGE;
        return 0;
    }
    if (request == DMA_BUF_IOCTL_SYNC) {
        if (static_cast<dma_buf_sync *>(arg)->flags == DMA_BUF_SYNC_WRITE)
            ++dev.copies;
        return 0;
    }
    assert(request == VIDIOC_QUERYBUF || request == VIDIOC_QBUF || request == VIDIOC_DQBUF);
    auto &q = *static_cast<v4l2_buffer *>(arg);
    auto &p = q.m.planes[0];
    if (request == VIDIOC_QUERYBUF) {
        p.length = q.type == out ? slot : dev.bytes + 4096;
        p.m.mem_offset = q.index * slot;
        return 0;
    }
    if (request == VIDIOC_QBUF) {
        if (q.type == out) {
            assert(!dev.source && p.bytesused == 4 && p.length == slot);
            if (fault == Fault::Submit && dev.frames)
                return fail(EIO);
            dev.event = !dev.frames || fault == Fault::Change;
            ++dev.frames;
            dev.stamp = q.timestamp;
            dev.source = true;
            dev.output = q.index;
        } else if (dev.dmabuf) {
            if (input_first)
                assert(dev.frames == dev.completed + 1);
            assert(!dev.queued && q.memory == V4L2_MEMORY_DMABUF && p.length == dev.bytes);
            assert(dev.expected < 0 || p.m.fd == dev.expected);
            if (fault == Fault::Enqueue || (fault == Fault::LateCapture && dev.completed))
                return fail(EINVAL);
            dev.destination = p.m.fd;
            dev.queued = true;
            dev.capture = q.index;
        } else {
            assert(q.type == cap && q.memory == V4L2_MEMORY_MMAP);
            if (!q.index)
                dev.queued = true;
        }
        return 0;
    }
    if (q.type == out && dev.source) {
        dev.source = false;
        q.index = dev.output;
        q.timestamp = dev.stamp;
        if (fault == Fault::Input)
            q.flags = V4L2_BUF_FLAG_ERROR;
        return 0;
    }
    if (q.type != cap || !dev.queued || dev.frames == dev.completed || dev.starts != 2)
        return fail(EAGAIN);
    if (dev.defer) {
        dev.defer = false;
        return fail(EAGAIN);
    }
    assert(dev.destination >= 0);
    assert(q.memory == unsigned(dev.dmabuf ? V4L2_MEMORY_DMABUF : V4L2_MEMORY_MMAP));
    dev.queued = false;
    mark(dev.destination, dev.pitch, ++dev.completed);
    q.index = dev.capture + (fault == Fault::Index);
    q.timestamp = dev.stamp;
    q.timestamp.tv_usec += fault == Fault::Timestamp;
    q.length = fault == Fault::Length ? 0 : 1;
    p.m.fd = dev.destination + (fault == Fault::Fd);
    p.data_offset = fault == Fault::Offset;
    p.bytesused = dev.bytes - (fault == Fault::Used);
    if (fault == Fault::Error)
        q.flags = V4L2_BUF_FLAG_ERROR;
    if (fault == Fault::Last)
        q.flags = V4L2_BUF_FLAG_LAST;
    return 0;
}

static std::shared_ptr<Surface> make_surface(unsigned height, bool ten, Fault mode, bool external) {
    auto s = std::make_shared<Surface>();
    s->width = w;
    s->height = height;
    s->fourcc = ten ? VA_FOURCC_P010 : VA_FOURCC_NV12;
    if (mode == Fault::Private)
        return s;
    s->persistent_export = true;
    s->memory = std::make_shared<Memory>();
    auto &m = *s->memory;
    m.width = w;
    m.height = height;
    m.fourcc = s->fourcc;
    m.origin = external ? MemoryOrigin::Imported : MemoryOrigin::MsmWriteCombined;
    m.stride = dev.pitch + (mode == Fault::Pitch ? 128 : 0);
    m.storage_height = rows;
    m.size = m.stride * rows * 3 / 2;
    m.fd = backing(m.size);
    return s;
}
static void exercise(VAProfile profile, unsigned height, Fault fault, unsigned count = 1) {
    const bool ten = is_10bit(profile), vp9 = is_vp9(profile);
    dev = {};
    dev.pitch = ten ? w * 2 : w;
    dev.bytes = dev.pitch * rows * 3 / 2;
    dev.fault = fault;
    const bool normal = fault == Fault::None;
    const bool broken = fault >= Fault::Timestamp;
    const bool copied = !broken && !normal && fault != Fault::Private;
    const int fd = backing(4 * slot);
    const std::vector<uint8_t> picture{0, 0, 1, 0x65};
    const Bitstream payload(picture);
    if (fault == Fault::Override)
        assert(!setenv("IRIS_VAAPI_COPY", "cpu", 1));
    else
        assert(!unsetenv("IRIS_VAAPI_COPY"));
    std::array<std::shared_ptr<Surface>, 4> pool{};
    for (unsigned i = 0; i < pool.size(); ++i)
        pool[i] = make_surface(height, ten, fault, i % 2);
    {
        Decoder decoder("/proc/self/fd/" + std::to_string(fd), w, height, 4, profile,
                        ten ? VA_RT_FORMAT_YUV420_10 : VA_RT_FORMAT_YUV420, -1);
        bool rejected = false;
        for (unsigned i = 0; i < count; ++i) {
            auto s = pool[i % pool.size()];
            dev.expected = s->memory ? s->memory->fd : -1;
            try {
                decoder.submit(payload, s);
                decoder.sync(s);
                verify(*s, i + 1);
            } catch (const Error &) {
                rejected = true;
                assert(broken && !s->pending && dev.stops == 2);
                break;
            }
        }
        assert(rejected == broken);
        if (normal) {
            assert(dev.dmabuf && dev.completed == count && !dev.exported && !dev.copies);
            assert(!dev.temporary && dev.touches == (vp9 || w < 3840 ? 0u : count));
            assert(dev.queries == (vp9 ? 0u : 2u));
        } else if (!broken) {
            assert(!dev.dmabuf && dev.exported == 32 && dev.copies == unsigned(copied));
            assert(dev.released == unsigned(fault == Fault::Slots || fault == Fault::Enqueue));
        }
        if (!broken)
            decoder.finish();
    }
    assert(dev.starts == 2 && dev.stops == 2 && !close(fd));
}
static void mixed(VAProfile profile, unsigned height) {
    const bool ten = is_10bit(profile);
    dev = {};
    dev.pitch = ten ? w * 2 : w;
    dev.bytes = dev.pitch * rows * 3 / 2;
    const int fd = backing(4 * slot);
    const std::vector<uint8_t> data{0, 0, 1, 0x65};
    const Bitstream payload(data);
    auto exact = make_surface(height, ten, Fault::None, true);
    auto other = make_surface(height, ten, Fault::Pitch, true);
    auto unbacked = make_surface(height, ten, Fault::Private, false);
    const auto first = exact->memory, pitched = other->memory;
    const unsigned guard = 0x56783412;
    const off_t guard_at = dev.pitch;
    assert(pwrite(pitched->fd, &guard, sizeof(guard), guard_at) == sizeof(guard));
    {
        Decoder decoder("/proc/self/fd/" + std::to_string(fd), w, height, 4, profile,
                        ten ? VA_RT_FORMAT_YUV420_10 : VA_RT_FORMAT_YUV420, -1);
        dev.expected = first->fd;
        decoder.submit(payload, exact);
        decoder.sync(exact);
        assert(dev.dmabuf && dev.copies == 0);
        verify(*exact, 1);
        dev.expected = -1;
        decoder.submit(payload, other);
        decoder.sync(other);
        assert(other->memory == pitched && dev.copies == 1 && dev.temporary == 1);
        verify(*other, 2);
        unsigned marker = 0;
        assert(pread(pitched->fd, &marker, sizeof(marker), guard_at) == sizeof(marker));
        assert(marker == guard);
        // No further sync is guaranteed for a private destination. An
        // overlapping submission must drain it before reusing the queue.
        dev.defer = true;
        decoder.submit(payload, unbacked);
        assert(unbacked->pending);
        dev.expected = first->fd;
        decoder.submit(payload, exact);
        decoder.sync(exact);
        verify(*unbacked, 3);
        verify(*exact, 4);
        assert(exact->memory == first && dev.copies == 1 && dev.temporary == 2);
        assert(dev.completed == 4 && dev.exported == 0 && dev.touches == (is_vp9(profile) || w < 3840 ? 0u : 4u));
        decoder.finish();
    }
    assert(dev.starts == 2 && dev.stops == 2 && !close(fd));
}
int main(int argc, char **argv) {
    // Older Core Meta recipes run the original UHD suite without arguments.
    const bool ordered = argc == 2 && std::string(argv[1]) == "--ordered-direct";
    input_first = ordered || (argc == 2 && std::string(argv[1]) == "--vp9-direct");
    assert(argc == 1 || input_first);
    assert(!unsetenv("IRIS_VAAPI_DUMP"));
    for (auto p : {VAProfileVP9Profile0, VAProfileVP9Profile2, VAProfileH264ConstrainedBaseline,
                   VAProfileH264Main, VAProfileH264High, VAProfileHEVCMain, VAProfileHEVCMain10})
        exercise(p, h, Fault::None, 480);
    for (auto p : {VAProfileHEVCMain, VAProfileHEVCMain10})
        exercise(p, rows, Fault::None, 480);
    for (auto f : {Fault::Delay, Fault::Unreadable, Fault::Layout, Fault::Refused, Fault::Slots,
                   Fault::Enqueue, Fault::Override, Fault::Private, Fault::Pitch, Fault::Timestamp,
                   Fault::Index, Fault::Fd, Fault::Used, Fault::Offset, Fault::Length, Fault::Error,
                   Fault::Last, Fault::Input, Fault::Change, Fault::Submit})
        exercise(VAProfileH264High, h, f, f == Fault::Submit || f == Fault::Change ? 2 : 1);
    mixed(VAProfileH264High, h);
    mixed(VAProfileHEVCMain10, rows);
    if (input_first) {
        struct Size { unsigned width, height, padded; };
        for (auto size : {Size{1280, 720, 736}, Size{1920, 1080, 1088}, Size{2560, 1440, 1440}}) {
            w = size.width;
            rows = size.padded;
            exercise(VAProfileVP9Profile0, size.height, Fault::None, 480);
            mixed(VAProfileVP9Profile0, size.height);
            exercise(VAProfileVP9Profile0, size.height, Fault::LateCapture, 2);
            for (auto fault : {Fault::Pitch, Fault::Layout, Fault::Override, Fault::Enqueue})
                exercise(VAProfileVP9Profile0, size.height, fault);
            if (ordered) {
                for (auto profile : {VAProfileH264ConstrainedBaseline, VAProfileH264Main,
                                     VAProfileH264High, VAProfileHEVCMain}) {
                    exercise(profile, size.height, Fault::None, 480);
                    mixed(profile, size.height);
                    for (auto fault : {Fault::Delay, Fault::Unreadable, Fault::Pitch, Fault::Layout,
                                       Fault::Override, Fault::Enqueue, Fault::Timestamp})
                        exercise(profile, size.height, fault);
                    exercise(profile, size.height, Fault::LateCapture, 2);
                }
            }
        }
        puts("VP9 direct capture, mixed pools and fallback passed at 720p, 1080p and 1440p");
        if (ordered)
            puts("Ordered AVC and HEVC capture and reorder fallback passed below UHD");
    }
    puts("Direct 4K CAPTURE, exact ownership, fallback, power notifications and failures passed");
}
