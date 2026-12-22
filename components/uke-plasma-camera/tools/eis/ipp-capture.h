// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <string.h>
#include <sys/ioctl.h>
#include <time.h>
#include <linux/videodev2.h>
#include <linux/qcom-camss-config.h>

#if __BYTE_ORDER__ != __ORDER_LITTLE_ENDIAN__
#error The Uke calibration bundle uses little endian payloads
#endif

/* The caller owns a dedicated nonblocking PIX fd. Use it before STREAMON
 * and after STREAMOFF. Do not open a second descriptor for the events. */
static inline int ipp_subscription(int fd, int enable)
{
    struct v4l2_event_subscription sub;
    int flags = fcntl(fd, F_GETFL);
    if (flags < 0)
        return -errno;
    if (!(flags & O_NONBLOCK))
        return -EINVAL;
    memset(&sub, 0, sizeof(sub));
    sub.type = V4L2_EVENT_CAMSS_IPP_TIMING;
    int rc;
    do {
        rc = ioctl(fd, enable ? VIDIOC_SUBSCRIBE_EVENT : VIDIOC_UNSUBSCRIBE_EVENT, &sub);
    } while (rc < 0 && errno == EINTR);
    return rc < 0 ? -errno : 0;
}

struct ipp_record {
    uint32_t sequence, index;
    uint64_t timestamp_us;
    char event_hex[129];
};

static inline int ipp_match(const struct v4l2_event *event, const struct v4l2_buffer *buffer,
                            uint32_t csid, struct ipp_record *out)
{
    struct camss_ipp_timing timing;
    static const char digits[] = "0123456789abcdef";
    if (sizeof(timing) != sizeof(event->u.data) || event->type != V4L2_EVENT_CAMSS_IPP_TIMING ||
        event->id || buffer->type != V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE ||
        (buffer->flags & V4L2_BUF_FLAG_ERROR) ||
        (buffer->flags & V4L2_BUF_FLAG_TIMESTAMP_MASK) != V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC ||
        (buffer->flags & V4L2_BUF_FLAG_TSTAMP_SRC_MASK) != V4L2_BUF_FLAG_TSTAMP_SRC_EOF)
        return -EINVAL;
    memcpy(&timing, event->u.data, sizeof(timing));
    if (timing.csid != csid || timing.sequence != buffer->sequence || timing.index != buffer->index ||
        !timing.completion_ns || timing.completion_boot_ns < timing.completion_ns ||
        buffer->timestamp.tv_sec != (int64_t)(timing.completion_ns / 1000000000) ||
        buffer->timestamp.tv_usec != (int64_t)(timing.completion_ns % 1000000000 / 1000))
        return -ESTALE;
    if (!(timing.flags & CAMSS_IPP_TIMING_VALID) ||
        timing.flags & ~(CAMSS_IPP_TIMING_VALID | CAMSS_IPP_TIMING_PREVIOUS_SOF) ||
        timing.reserved[0] || timing.reserved[1] || !timing.previous_eof_ticks ||
        timing.previous_eof_ticks >= timing.sof_ticks || timing.sof_ticks >= timing.eof_ticks)
        return -ENODATA;
    out->sequence = buffer->sequence;
    out->index = buffer->index;
    out->timestamp_us = timing.completion_ns / 1000;
    for (unsigned int i = 0; i < sizeof(event->u.data); ++i) {
        out->event_hex[2*i] = digits[event->u.data[i] >> 4];
        out->event_hex[2*i+1] = digits[event->u.data[i] & 15];
    }
    out->event_hex[128] = 0;
    return 0;
}

/* Call after each DQBUF and before QBUF. A lost event invalidates the run.
 * The first receiver pair after startup can lack a previous EOF. */
static inline int ipp_record_frame(int fd, const struct v4l2_buffer *buffer,
                                   uint32_t csid, struct ipp_record *out)
{
    struct v4l2_event event;
    int rc;
    do {
        rc = ioctl(fd, VIDIOC_DQEVENT, &event);
    } while (rc < 0 && errno == EINTR);
    return rc < 0 ? -errno : ipp_match(&event, buffer, csid, out);
}
