// SPDX-License-Identifier: MIT
#pragma once
#include "common.hpp"

constexpr unsigned slot = 2 * block, pool = 6;

// One decoder per test process. The two queues share tokens but do not have
// to use the same slot index. Verify the exported object, not its fd number.
struct DecodeQueues {
    unsigned frames = 0, done = 0, stops = 0, pitch = 0, output_index = 0, capture_index = 0;
    unsigned delay_writes = 0, delay_reads = 0, syncs = 0, direct = 0;
    int fd = -1;
    bool input = false, destination = false, event = false;
    timeval timestamp{};
    ino_t target = 0;
};

template<class Fixture>
static int handle_decode_ioctl(Fixture &state, int fd, unsigned long request, void *arg) {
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
    if (request == VIDIOC_SUBSCRIBE_EVENT || request == VIDIOC_STREAMON)
        return 0;
    if (request == VIDIOC_STREAMOFF) {
        ++state.stops;
        return 0;
    }
    if (request == VIDIOC_S_CTRL || request == VIDIOC_G_CTRL) {
        auto &v = *static_cast<v4l2_control *>(arg);
        const bool enable = v.id == V4L2_CID_MPEG_VIDEO_DEC_DISPLAY_DELAY_ENABLE;
        if (!enable && v.id != V4L2_CID_MPEG_VIDEO_DEC_DISPLAY_DELAY) {
            assert(request == VIDIOC_G_CTRL);
            v.value = 8;
            return 0;
        }
        const unsigned bit = enable ? 1 : 2;
        if (request == VIDIOC_S_CTRL) {
            assert(v.value == int(enable));
            state.delay_writes |= bit;
        } else {
            assert(state.delay_writes == 3);
            state.delay_reads |= bit;
            v.value = int(enable);
        }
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
        ++state.syncs;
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
            assert(!state.input && p.length == slot && p.bytesused <= slot);
            state.check_bytes(fd, q.index * slot, p.bytesused);
            assert(!q.timestamp.tv_sec && q.timestamp.tv_usec == state.frames + 1);
            state.event = !state.frames++;
            state.timestamp = q.timestamp;
            state.input = true;
            state.output_index = q.index;
        } else {
            assert(!state.destination && q.type == capture && q.memory == V4L2_MEMORY_DMABUF);
            assert(inode(p.m.fd) == state.target && p.length == state.pitch * rows * 3 / 2);
            ++state.direct;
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
