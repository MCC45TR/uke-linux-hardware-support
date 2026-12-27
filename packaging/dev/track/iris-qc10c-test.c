/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* Exercise the same GstVideoMeta and format negotiation as the encoder.
 * A memfd stands in for the descriptor. Nothing maps it or uses a device. */
#include <assert.h>
#include <stdarg.h>
#include <stdio.h>
#include <sys/mman.h>

#include "gstv4l2object.c"
GST_DEBUG_CATEGORY (v4l2_debug);

enum failure {
  NONE,
  FORMAT_ERROR,
  WRONG_WIDTH,
  WRONG_HEIGHT,
  WRONG_STRIDE,
  WRONG_FORMAT,
  TOO_LARGE,
  TOO_SMALL,
  WRONG_PLANES,
  WRONG_FIELD,
  CROP_ERROR,
  CROP_SIZE,
  CROP_ORIGIN
};

static struct v4l2_fmtdesc desc = { .pixelformat = V4L2_PIX_FMT_QC10C };
static guint width, height, storage_width, storage_height, pitch;
static guint formats, selections;
static enum failure fault;

static guint
align_up (guint n, guint d)
{
  return (n + d - 1) / d * d;
}

/* Independent TP10 layout, one metadata and one sample area per plane. */
static guint
plane_size (guint h)
{
  guint meta_pitch = align_up ((width + 47) / 48, 64);
  return align_up (meta_pitch * align_up ((h + 3) / 4, 16), 4096)
         + align_up (pitch * align_up (h, 16), 4096);
}

static guint
frame_size (guint h)
{
  return plane_size (h) + plane_size (h / 2);
}

static gint
device_ioctl (gint fd, ioctl_req_t request, ...)
{
  va_list args;
  gint rc = 0;

  va_start (args, request);
  assert (fd == 99);
  if (request == VIDIOC_S_FMT) {
    struct v4l2_format *fmt = va_arg (args, struct v4l2_format *);
    struct v4l2_pix_format_mplane *pix = &fmt->fmt.pix_mp;
    ++formats;
    assert (formats == 1 && selections == 0);
    assert (fmt->type == V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE);
    assert (pix->width == width && pix->height == storage_height);
    assert (pix->pixelformat == V4L2_PIX_FMT_QC10C);
    assert (pix->colorspace == V4L2_COLORSPACE_BT2020);
    assert (pix->xfer_func == V4L2_XFER_FUNC_SMPTE2084);
    pix->width = storage_width;
    pix->plane_fmt[0].sizeimage = frame_size (storage_height);
    switch (fault) {
    case FORMAT_ERROR:
      rc = -1;
      break;
    case WRONG_WIDTH:
      pix->width -= 192;
      break;
    case WRONG_HEIGHT:
      pix->height -= 16;
      break;
    case WRONG_FORMAT:
      pix->pixelformat = V4L2_PIX_FMT_P010;
      break;
    case WRONG_STRIDE:
      pix->plane_fmt[0].bytesperline += 256;
      break;
    case TOO_SMALL:
      --pix->plane_fmt[0].sizeimage;
      break;
    case TOO_LARGE:
      ++pix->plane_fmt[0].sizeimage;
      break;
    case WRONG_PLANES:
      pix->num_planes = 2;
      break;
    case WRONG_FIELD:
      pix->field = V4L2_FIELD_INTERLACED;
      break;
    default:
      break;
    }
  } else if (request == VIDIOC_S_SELECTION) {
    struct v4l2_selection *sel = va_arg (args, struct v4l2_selection *);
    ++selections;
    assert (selections == 1 && formats == 1);
    assert (sel->type == V4L2_BUF_TYPE_VIDEO_OUTPUT);
    assert (sel->target == V4L2_SEL_TGT_CROP && !sel->flags);
    assert (sel->r.width == width && sel->r.height == height);
    assert (!sel->r.left && !sel->r.top);
    if (fault == CROP_ERROR)
      rc = -1;
    if (fault == CROP_SIZE)
      sel->r.height = storage_height;
    if (fault == CROP_ORIGIN)
      sel->r.left = 2;
  } else {
    assert (!"unexpected device call");
  }
  va_end (args);
  return rc;
}

static void
configure (GstV4l2Object *obj, guint w, guint h, guint rows)
{
  struct v4l2_pix_format_mplane *pix = &obj->format.fmt.pix_mp;
  GstVideoInfo *info = &obj->info.vinfo;
  *obj = (GstV4l2Object){ 0 };
  fault = NONE;
  formats = selections = 0;
  width = w;
  height = h;
  storage_width = align_up (w, 192);
  storage_height = rows;
  pitch = storage_width / 3 * 4;
  obj->type = V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE;
  obj->mode = GST_V4L2_IO_DMABUF_IMPORT;
  obj->ioctl = device_ioctl;
  obj->video_fd = 99;
  strcpy ((char *)obj->vcap.driver, "iris_driver");
  strcpy ((char *)obj->vcap.card, "Iris Encoder");
  obj->format.type = obj->type;
  pix->width = storage_width;
  pix->height = align_up (height, 16);
  pix->num_planes = 1;
  pix->plane_fmt[0].bytesperline = pitch;
  pix->plane_fmt[0].sizeimage = frame_size (pix->height);
  pix->pixelformat = desc.pixelformat;
  pix->field = V4L2_FIELD_NONE;
  pix->colorspace = V4L2_COLORSPACE_BT2020;
  pix->xfer_func = V4L2_XFER_FUNC_SMPTE2084;
  obj->info.drm_fourcc = DRM_FORMAT_P030;
  obj->info.drm_modifier = DRM_FORMAT_MOD_QCOM_COMPRESSED;
  gst_video_info_init (info);
  assert (
      gst_video_info_set_format (info, GST_VIDEO_FORMAT_DMA_DRM, width, height));
  assert (gst_v4l2_object_save_format (obj, &desc, &obj->format, &obj->info,
                                       &obj->align));
  assert (obj->qcom_compressed && info->offset[1] == plane_size (pix->height));
}

static GstBuffer *
picture (guint rows)
{
  GstBuffer *buf = gst_buffer_new ();
  GstAllocator *allocator = gst_dmabuf_allocator_new ();
  gsize size = frame_size (rows);
  int fd = memfd_create ("frame", MFD_CLOEXEC);
  gsize offsets[GST_VIDEO_MAX_PLANES] = { 0, plane_size (rows) };
  gint strides[GST_VIDEO_MAX_PLANES] = { pitch, pitch };
  assert (fd >= 0 && !ftruncate (fd, size));
  GstMemory *mem = gst_dmabuf_allocator_alloc (allocator, fd, size);
  assert (mem);
  gst_buffer_append_memory (buf, mem);
  gst_object_unref (allocator);
  assert (gst_buffer_add_video_meta_full (buf, GST_VIDEO_FRAME_FLAG_NONE,
                                          GST_VIDEO_FORMAT_DMA_DRM, width, rows,
                                          2, offsets, strides));
  if (rows > height) {
    GstVideoCropMeta *crop = gst_buffer_add_video_crop_meta (buf);
    crop->width = width;
    crop->height = height;
  }
  return buf;
}

static void
check_stream (guint w, guint h, guint rows, gboolean padding)
{
  GstV4l2Object obj;
  configure (&obj, w, h, rows);
  GstBuffer *buf = picture (rows);
  GstVideoMeta *meta = gst_buffer_get_video_meta (buf);
  guint change = rows != align_up (h, 16);
  if (padding) {
    meta->height = h;
    meta->alignment.padding_bottom = rows - h;
  }
  if (w == 3840 && h == 2160 && rows == 2176) {
    assert (obj.info.vinfo.offset[1] == 11128832 && meta->offset[1] == 11210752);
    assert (obj.info.vinfo.size == 16736256
            && gst_buffer_get_size (buf) == 16818176);
  }
  GstMemory *memory = gst_buffer_peek_memory (buf, 0);
  for (guint i = 0; i < 120; i++) {
    assert (gst_v4l2_object_match_iris_input (&obj, buf, i != 0));
    assert (memory == gst_buffer_peek_memory (buf, 0));
    assert (obj.info.vinfo.offset[1] == meta->offset[1]);
    assert (obj.info.vinfo.size == frame_size (rows));
    assert (obj.format.fmt.pix_mp.height == rows
            && obj.align.padding_bottom == rows - h);
    assert (GST_V4L2_WIDTH (&obj) == w && GST_V4L2_HEIGHT (&obj) == h);
    assert (formats == change && selections == change);
  }
  gst_buffer_unref (buf);
}
static void
check_metadata (void)
{
  GstV4l2Object obj;
  configure (&obj, 3840, 2160, 2176);
  GstBuffer *buf = picture (2176);
  GstVideoMeta *meta = gst_buffer_get_video_meta (buf);
  GstVideoCropMeta *crop = gst_buffer_get_video_crop_meta (buf);
  assert (meta && crop);
  assert (!gst_v4l2_object_match_iris_input (&obj, buf, TRUE));
  assert (!gst_v4l2_object_match_iris_input (&obj, NULL, FALSE));
#define REJECT(field, value)                                       \
  do {                                                             \
    __typeof__ (field) original = (field);                         \
    (field) = (value);                                             \
    assert (!gst_v4l2_object_match_iris_input (&obj, buf, FALSE)); \
    (field) = original;                                            \
  } while (0)
  REJECT (meta->format, GST_VIDEO_FORMAT_NV12);
  REJECT (meta->n_planes, 1);
  REJECT (meta->n_planes, 3);
  REJECT (meta->offset[0], 4096);
  REJECT (meta->offset[1], meta->offset[1] + 1);
  REJECT (meta->offset[1], meta->offset[1] - 1);
  REJECT (meta->offset[1], obj.info.vinfo.offset[1]);
  REJECT (meta->stride[0], pitch + 256);
  REJECT (meta->stride[1], pitch - 256);
  REJECT (meta->stride[0], -1);
  REJECT (meta->width, 3838);
  REJECT (meta->height, 2144);
  REJECT (meta->height, 2160);
  REJECT (meta->height, UINT32_MAX);
  REJECT (meta->alignment.padding_top, 2);
  REJECT (meta->alignment.padding_left, 2);
  REJECT (meta->alignment.padding_bottom, UINT32_MAX);
  REJECT (crop->x, 1);
  REJECT (crop->y, 1);
  REJECT (crop->width, 3838);
  REJECT (crop->height, 2176);
#undef REJECT
  assert (gst_buffer_remove_meta (buf, &meta->meta));
  assert (!gst_v4l2_object_match_iris_input (&obj, buf, FALSE));
  gst_buffer_unref (buf);
  buf = picture (2176);
  gst_buffer_resize (buf, 0, frame_size (2176) - 1);
  assert (!gst_v4l2_object_match_iris_input (&obj, buf, FALSE));
  gst_buffer_unref (buf);
  buf = picture (2176);
  gst_buffer_resize (buf, 128, -1);
  assert (!gst_v4l2_object_match_iris_input (&obj, buf, FALSE));
  gst_buffer_unref (buf);
  buf = picture (2176);
  gst_buffer_append_memory (buf, gst_allocator_alloc (NULL, 16, NULL));
  assert (!gst_v4l2_object_match_iris_input (&obj, buf, FALSE));
  gst_buffer_remove_all_memory (buf);
  assert (!gst_v4l2_object_match_iris_input (&obj, buf, FALSE));
  gst_buffer_append_memory (buf,
                            gst_allocator_alloc (NULL, frame_size (2176), NULL));
  assert (!gst_v4l2_object_match_iris_input (&obj, buf, FALSE));
  gst_buffer_unref (buf);
  buf = picture (2160);
  meta = gst_buffer_get_video_meta (buf);
  assert (gst_buffer_remove_meta (buf, &meta->meta));
  assert (gst_v4l2_object_match_iris_input (&obj, buf, FALSE));
  gst_buffer_unref (buf);
  assert (!formats && !selections);
}

static void
check_responses (void)
{
  GstV4l2Object obj;
  for (guint i = FORMAT_ERROR; i <= CROP_ORIGIN; i++) {
    configure (&obj, 3840, 2160, 2176);
    GstBuffer *buf = picture (2176);
    fault = i;
    assert (!gst_v4l2_object_match_iris_input (&obj, buf, FALSE));
    assert (obj.iris_needs_format == (i != FORMAT_ERROR));
    assert (obj.info.vinfo.size == frame_size (2160));
    assert (obj.format.fmt.pix_mp.height == 2160);
    gst_buffer_unref (buf);
    buf = picture (2160);
    assert (gst_v4l2_object_match_iris_input (&obj, buf, FALSE)
            == (i == FORMAT_ERROR));
    assert (formats == 1 && selections == (i >= CROP_ERROR));
    gst_buffer_unref (buf);
  }
}

static void
check_scope (void)
{
  GstV4l2Object obj;
  for (guint i = 0; i < 7; i++) {
    configure (&obj, 3840, 2160, 2176);
    switch (i) {
    case 0:
      obj.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
      break;
    case 1:
      obj.mode = GST_V4L2_IO_MMAP;
      break;
    case 2:
      obj.format.fmt.pix_mp.pixelformat = V4L2_PIX_FMT_QC08C;
      break;
    case 3:
      obj.qcom_compressed = FALSE;
      break;
    case 4:
      strcpy ((char *)obj.vcap.card, "Iris Decoder");
      break;
    case 5:
      strcpy ((char *)obj.vcap.driver, "other_driver");
      break;
    case 6:
      obj.format.fmt.pix_mp.pixelformat = V4L2_PIX_FMT_P010;
      break;
    }
    assert (gst_v4l2_object_match_iris_input (&obj, NULL, FALSE));
    assert (!formats && !selections);
  }
}

int
main (int argc, char **argv)
{
  gst_init (&argc, &argv);
  check_stream (3840, 2160, 2176, FALSE);
  check_stream (3840, 2160, 2176, TRUE);
  check_stream (3840, 2160, 2160, FALSE);
  check_stream (1920, 1080, 1088, FALSE);
  check_stream (1600, 1068, 1088, FALSE);
  check_stream (1600, 1068, 1072, FALSE);
  check_stream (1280, 720, 736, FALSE);
  check_metadata ();
  check_responses ();
  check_scope ();
  gst_deinit ();
  puts ("Iris QC10C layouts passed, 840 input checks, 12 simulated device "
        "faults, 7 bypass paths");
  return 0;
}
