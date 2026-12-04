// SPDX-License-Identifier: MIT
#include <stddef.h>
#include <xf86drm.h>
#include <xf86drmMode.h>

_Static_assert(sizeof(drmVBlank) == 24, "vblank union size");
_Static_assert(offsetof(drmVBlankReply, tval_usec) == 16, "vblank timestamp layout");
_Static_assert(DRM_CAP_TIMESTAMP_MONOTONIC == 6, "DRM monotonic timestamp capability");
_Static_assert(DRM_MODE_OBJECT_CRTC == 0xcccccccc, "DRM CRTC object type");
_Static_assert(DRM_VBLANK_RELATIVE == 1, "relative vblank request");
_Static_assert((DRM_VBLANK_HIGH_CRTC_MASK >> DRM_VBLANK_HIGH_CRTC_SHIFT) == 31, "vblank CRTC index");
