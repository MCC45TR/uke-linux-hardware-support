/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* Use production negotiation code and real parser caps. No video device. */
#include <assert.h>
#include <stdio.h>

#include "gstv4l2videodec.c"

static guint checks;

static GstCaps *
make_input (const gchar * color)
{
  GstCaps *caps = gst_caps_new_simple ("video/x-vp9",
      "width", G_TYPE_INT, 3840, "height", G_TYPE_INT, 2160,
      "framerate", GST_TYPE_FRACTION, 30, 1,
      "chroma-format", G_TYPE_STRING, "4:2:0",
      "bit-depth-luma", G_TYPE_UINT, 10,
      "bit-depth-chroma", G_TYPE_UINT, 10,
      "parsed", G_TYPE_BOOLEAN, TRUE,
      "alignment", G_TYPE_STRING, "super-frame",
      "profile", G_TYPE_STRING, "2", NULL);

  if (color)
    gst_caps_set_simple (caps, "colorimetry", G_TYPE_STRING, color, NULL);
  return caps;
}

static void
check (GstV4l2VideoDec * dec, const gchar * expected)
{
  GstVideoColorimetry chosen, original;
  GstCaps *saved = dec->input_state && dec->input_state->caps ?
      gst_caps_copy (dec->input_state->caps) : NULL;

  assert (gst_video_colorimetry_from_string (&original, "bt709"));
  chosen = original;
  if (expected) {
    assert (gst_v4l2_video_dec_iris_color (dec, &chosen));
    assert (gst_video_colorimetry_matches (&chosen, expected));
  } else {
    assert (!gst_v4l2_video_dec_iris_color (dec, &chosen));
    assert (gst_video_colorimetry_is_equal (&chosen, &original));
  }
  if (saved) {
    assert (gst_caps_is_equal (saved, dec->input_state->caps));
    gst_caps_unref (saved);
  }
  ++checks;
}

static void
check_layout (GstV4l2VideoDec * dec, const gchar * color)
{
  GstVideoInfoDmaDrm info, output;
  GstCaps *linear, *compressed, *offer;
  GstPadTemplate *templ;
  GstPad *sink;

  gst_video_info_dma_drm_init (&info);
  assert (gst_video_info_set_format (&info.vinfo, GST_VIDEO_FORMAT_P010_10LE,
          3840, 2160));
  info.drm_fourcc = DRM_FORMAT_P010;
  info.drm_modifier = DRM_FORMAT_MOD_LINEAR;
  assert (gst_v4l2_video_dec_iris_color (dec, &info.vinfo.colorimetry));
  linear = gst_video_info_dma_drm_to_caps (&info);
  assert (linear && gst_caps_is_fixed (linear));
  assert (gst_video_info_dma_drm_from_caps (&output, linear));
  assert (gst_video_colorimetry_matches (&output.vinfo.colorimetry, color));
  assert (output.drm_fourcc == DRM_FORMAT_P010);

  offer = gst_caps_from_string ("video/x-raw(memory:DMABuf),format=DMA_DRM,"
      "drm-format=(string)P030:0x0500000000000001");
  templ = gst_pad_template_new ("sink", GST_PAD_SINK, GST_PAD_ALWAYS, offer);
  sink = gst_pad_new_from_template (templ, "sink");
  gst_object_unref (templ);
  dec->parent.srcpad = gst_pad_new ("src", GST_PAD_SRC);
  assert (gst_pad_link (dec->parent.srcpad, sink) == GST_PAD_LINK_OK);
  compressed = gst_v4l2_video_dec_qcom_caps (&dec->parent,
      info.drm_fourcc, linear, offer);
  assert (compressed && gst_caps_is_fixed (compressed));
  assert (gst_video_info_dma_drm_from_caps (&output, compressed));
  assert (output.drm_fourcc == DRM_FORMAT_P030);
  assert (output.drm_modifier == DRM_FORMAT_MOD_QCOM_COMPRESSED);
  assert (gst_video_colorimetry_matches (&output.vinfo.colorimetry, color));
  gst_caps_unref (compressed);
  offer = gst_caps_make_writable (offer);
  gst_caps_set_simple (offer, "colorimetry", G_TYPE_STRING, "bt709", NULL);
  assert (!gst_v4l2_video_dec_qcom_caps (&dec->parent,
          info.drm_fourcc, linear, offer));
  gst_pad_unlink (dec->parent.srcpad, sink);
  gst_clear_object (&dec->parent.srcpad);
  gst_object_unref (sink);
  gst_caps_unref (offer);
  gst_caps_unref (linear);
  checks += 3;
}

static void
exercise (guint32 fourcc, const gchar * color)
{
  GstV4l2VideoDec dec = { 0 };
  GstV4l2Object source = { 0 }, capture = { 0 };
  GstVideoCodecState input = { 0 };
  struct v4l2_pix_format_mplane *pix = &capture.format.fmt.pix_mp;
  const gchar *required[] = { "parsed", "chroma-format", "profile",
    "bit-depth-luma", "bit-depth-chroma", "colorimetry" };
  const gchar *invalid[] = { NULL, "bt709", "bt2020", "sRGB", "invalid",
    "bt2100-pqx", "bt2100-hlgx", "0:6:14:7", "2:3:14:7", "2:6:14:1" };

  dec.v4l2output = &source;
  dec.v4l2capture = &capture;
  source.type = source.format.type = V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE;
  source.format.fmt.pix_mp.pixelformat = V4L2_PIX_FMT_VP9;
  capture.type = capture.format.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
  strcpy ((char *) capture.vcap.driver, "iris_driver");
  strcpy ((char *) capture.vcap.card, "Iris Decoder");
  pix->pixelformat = fourcc;

  check (&dec, NULL);
  dec.input_state = &input;
  check (&dec, NULL);
  input.caps = gst_caps_new_any ();
  check (&dec, NULL);
  gst_caps_unref (input.caps);
  for (guint i = 0; i < G_N_ELEMENTS (invalid); ++i) {
    input.caps = make_input (invalid[i]);
    check (&dec, NULL);
    gst_caps_unref (input.caps);
  }
  for (guint i = 0; i < G_N_ELEMENTS (required); ++i) {
    input.caps = make_input (color);
    gst_structure_remove_field (gst_caps_get_structure (input.caps, 0),
        required[i]);
    check (&dec, NULL);
    gst_caps_unref (input.caps);
  }
  input.caps = make_input (color);
  check (&dec, color);
  if (fourcc == V4L2_PIX_FMT_P010)
    check_layout (&dec, color);
#define REJECT(field, value) G_STMT_START { \
    __typeof__ (field) old = field; \
    field = value; check (&dec, NULL); field = old; \
  } G_STMT_END
  REJECT (capture.vcap.driver[0], 'X');
  REJECT (capture.vcap.card[0], 'X');
  REJECT (source.type, V4L2_BUF_TYPE_VIDEO_OUTPUT);
  REJECT (capture.type, V4L2_BUF_TYPE_VIDEO_CAPTURE);
  REJECT (source.format.fmt.pix_mp.pixelformat, V4L2_PIX_FMT_HEVC);
  REJECT (pix->pixelformat, V4L2_PIX_FMT_NV12);
  REJECT (pix->colorspace, V4L2_COLORSPACE_REC709);
  REJECT (pix->ycbcr_enc, V4L2_YCBCR_ENC_709);
  REJECT (pix->xfer_func, V4L2_XFER_FUNC_709);
  REJECT (pix->quantization, V4L2_QUANTIZATION_FULL_RANGE);
#undef REJECT
  check (&dec, color);
  gst_caps_set_simple (input.caps, "bit-depth-chroma", G_TYPE_UINT, 8, NULL);
  check (&dec, NULL);
  gst_caps_set_simple (input.caps, "bit-depth-chroma", G_TYPE_UINT, 10,
      "bit-depth-luma", G_TYPE_UINT, 12, NULL);
  check (&dec, NULL);
  gst_caps_set_simple (input.caps, "bit-depth-luma", G_TYPE_UINT, 10,
      "chroma-format", G_TYPE_STRING, "4:4:4", NULL);
  check (&dec, NULL);
  gst_caps_set_simple (input.caps, "chroma-format", G_TYPE_STRING, "4:2:0",
      "profile", G_TYPE_STRING, "0", NULL);
  check (&dec, NULL);
  gst_caps_set_simple (input.caps, "profile", G_TYPE_STRING, "2",
      "parsed", G_TYPE_BOOLEAN, FALSE, NULL);
  check (&dec, NULL);
  gst_caps_set_simple (input.caps, "parsed", G_TYPE_BOOLEAN, TRUE, NULL);
  gst_structure_set_name (gst_caps_get_structure (input.caps, 0), "video/x-h265");
  check (&dec, NULL);
  gst_caps_unref (input.caps);
}

int
main (int argc, char **argv)
{
  gst_init (&argc, &argv);
  exercise (V4L2_PIX_FMT_P010, GST_VIDEO_COLORIMETRY_BT2100_PQ);
  exercise (V4L2_PIX_FMT_QC10C, GST_VIDEO_COLORIMETRY_BT2100_PQ);
  exercise (V4L2_PIX_FMT_P010, GST_VIDEO_COLORIMETRY_BT2100_HLG);
  exercise (V4L2_PIX_FMT_QC10C, GST_VIDEO_COLORIMETRY_BT2100_HLG);
  printf ("Iris VP9 color checks passed, %u cases\n", checks);
  gst_deinit ();
  return 0;
}
