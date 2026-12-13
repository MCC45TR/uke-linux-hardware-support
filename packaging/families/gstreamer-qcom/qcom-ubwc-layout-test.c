/* SPDX-License-Identifier: LGPL-2.1-or-later */
#include "gstv4l2qcomlayout.h"
#include <stdlib.h>

int
main (void)
{
  uint32_t offset = 0;

  if (!gst_v4l2_qcom_layout (false, 1280, 736, 1280, 1445888, &offset) ||
      offset != 950272)
    return EXIT_FAILURE;
  if (!gst_v4l2_qcom_layout (true, 3264, 2144, 4352, 14102528, &offset) ||
      offset != 9400320)
    return EXIT_FAILURE;
  if (!gst_v4l2_qcom_layout (true, 3200, 2144, 4352, 14102528, &offset) ||
      offset != 9400320 ||
      gst_v4l2_qcom_layout (true, 3072, 2144, 4352, 14102528, &offset))
    return EXIT_FAILURE;
  if (gst_v4l2_qcom_layout (true, 3264, 2144, 6528, 14102528, &offset) ||
      gst_v4l2_qcom_layout (false, 1280, 736, 1280, 1000000, &offset) ||
      gst_v4l2_qcom_layout (false, 0, 736, 1280, 1445888, &offset) ||
      gst_v4l2_qcom_layout (false, UINT32_MAX, UINT32_MAX, 1280, 1445888, &offset))
    return EXIT_FAILURE;

  return EXIT_SUCCESS;
}
