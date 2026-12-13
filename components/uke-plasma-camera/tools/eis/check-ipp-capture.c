// SPDX-License-Identifier: GPL-2.0-or-later
#include "ipp-capture.h"
#include <assert.h>
#include <inttypes.h>
#include <stdio.h>
#include <unistd.h>

_Static_assert(sizeof(struct camss_ipp_timing) == 64, "Unexpected event size");
_Static_assert(V4L2_EVENT_CAMSS_IPP_TIMING == V4L2_EVENT_PRIVATE_START + 0x860, "Unexpected private event");

int main(void)
{
    assert(ipp_subscription(-1, 1) == -EBADF);
    int fd = open("/dev/null", O_RDONLY | O_NONBLOCK);
    assert(fd >= 0);
    assert(ipp_subscription(fd, 1) == -ENOTTY);
    for (unsigned int csid = 0; csid < 2; csid++) {
        for (unsigned int i = 0; i < 2; i++) {
            uint64_t ns = 1030000000ULL + 500000000ULL * i;
            uint64_t sof = 21120000ULL + 9600000ULL * i;
            struct v4l2_event e = { .type = V4L2_EVENT_CAMSS_IPP_TIMING, .sequence = 87 + i };
            struct v4l2_buffer b = {
                .index = i, .type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE,
                .flags = V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC, .sequence = i + 10,
                .timestamp = { .tv_sec = 1, .tv_usec = (ns % 1000000000) / 1000 },
            };
            struct camss_ipp_timing t = {
                .completion_ns = ns, .completion_boot_ns = ns + 100000000,
                .sof_ticks = sof, .eof_ticks = sof + 400000, .previous_eof_ticks = sof - 100000,
                .index = b.index, .sequence = b.sequence, .csid = csid, .flags = 1 + 2*i,
            };
            struct ipp_record rec = {0};
            memcpy(e.u.data, &t, sizeof(t));
            assert(ipp_record_frame(fd, &b, csid, &rec) == -ENOTTY);
            assert(ipp_match(&e, &b, csid, &rec) == 0);
            printf("{\"sequence\":%u,\"index\":%u,\"timestampUs\":\"%" PRIu64
                   "\",\"eventHex\":\"%s\"}\n", rec.sequence, rec.index, rec.timestamp_us, rec.event_hex);
            struct ipp_record before;
            memcpy(&before, &rec, sizeof(rec));
            assert(ipp_match(&e, &b, csid + 1, &rec) == -ESTALE);
            b.sequence++;
            assert(ipp_match(&e, &b, csid, &rec) == -ESTALE);
            b.sequence--;
            b.index++;
            assert(ipp_match(&e, &b, csid, &rec) == -ESTALE);
            b.index--;
            b.timestamp.tv_usec++;
            assert(ipp_match(&e, &b, csid, &rec) == -ESTALE);
            b.timestamp.tv_usec--;
            b.flags |= V4L2_BUF_FLAG_ERROR;
            assert(ipp_match(&e, &b, csid, &rec) == -EINVAL);
            b.flags &= ~V4L2_BUF_FLAG_ERROR;
            e.u.data[63] = 1;
            assert(ipp_match(&e, &b, csid, &rec) == -ENODATA);
            e.u.data[63] = 0;
            e.u.data[52] = 0;
            assert(ipp_match(&e, &b, csid, &rec) == -ENODATA);
            assert(!memcmp(&before, &rec, sizeof(rec)));
        }
    }
    assert(close(fd) == 0);
}
