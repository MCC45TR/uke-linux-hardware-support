/* SPDX-License-Identifier: LGPL-2.1-or-later */
#include <assert.h>
#include <stdarg.h>
#include <stdint.h>
#include <time.h>
#include <sys/ioctl.h>
#include <linux/videodev2.h>

typedef int gboolean;
typedef int gint;
typedef uint32_t guint32;
typedef unsigned long ioctl_req_t;
#define TRUE 1
#define FALSE 0

/* The RPM extracts this exact function from the prepared GStreamer source. */
#include "v4l2-coded-format-implementation.h"

static enum v4l2_buf_type expected_type;
static unsigned int get_calls, set_calls;
static int get_error, set_error, replace_codec;
static guint32 active_codec;

static gint
probe_ioctl(gint fd, ioctl_req_t request, ...)
{
  struct v4l2_format *format;
  va_list args;

  va_start(args, request);
  format = va_arg(args, struct v4l2_format *);
  va_end(args);
  assert(fd == 4 && format->type == expected_type);

  switch (request) {
    case VIDIOC_G_FMT:
      get_calls++;
      if (get_error)
        return -1;
      if (V4L2_TYPE_IS_MULTIPLANAR(expected_type)) {
        format->fmt.pix_mp.pixelformat = active_codec;
        format->fmt.pix_mp.width = 1280;
      } else {
        format->fmt.pix.pixelformat = active_codec;
        format->fmt.pix.width = 1280;
      }
      return 0;
    case VIDIOC_S_FMT:
      set_calls++;
      if (V4L2_TYPE_IS_MULTIPLANAR(expected_type)) {
        assert(format->fmt.pix_mp.pixelformat == V4L2_PIX_FMT_HEVC);
        assert(format->fmt.pix_mp.width == 1280);
        if (replace_codec)
          format->fmt.pix_mp.pixelformat = V4L2_PIX_FMT_H264;
      } else {
        assert(format->fmt.pix.pixelformat == V4L2_PIX_FMT_HEVC);
        assert(format->fmt.pix.width == 1280);
        if (replace_codec)
          format->fmt.pix.pixelformat = V4L2_PIX_FMT_H264;
      }
      return set_error ? -1 : 0;
    default:
      assert(0);
      return -1;
  }
}

static gboolean
select_hevc(void)
{
  return gst_v4l2_object_select_coded_format(4, probe_ioctl, expected_type,
      V4L2_PIX_FMT_HEVC);
}

int
main(void)
{
  expected_type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
  active_codec = V4L2_PIX_FMT_HEVC;
  assert(select_hevc());
  assert(get_calls == 1 && set_calls == 0);

  active_codec = V4L2_PIX_FMT_H264;
  assert(select_hevc());
  assert(get_calls == 2 && set_calls == 1);
  get_error = 1;
  assert(!select_hevc());
  assert(get_calls == 3 && set_calls == 1);
  get_error = 0;
  set_error = 1;
  assert(!select_hevc());
  set_error = 0;
  replace_codec = 1;
  assert(!select_hevc());
  replace_codec = 0;

  expected_type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
  assert(select_hevc());
  assert(get_calls == 6 && set_calls == 4);
  return 0;
}
