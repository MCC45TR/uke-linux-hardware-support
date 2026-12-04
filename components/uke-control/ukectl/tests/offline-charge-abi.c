// SPDX-License-Identifier: MIT
#include <drm.h>
#include <linux/input.h>
#include <stddef.h>
#include <stdio.h>

_Static_assert(sizeof(struct drm_mode_create_dumb) == 32, "DRM create payload size");
_Static_assert(offsetof(struct drm_mode_create_dumb, size) == 24, "DRM buffer size offset");
_Static_assert(sizeof(struct drm_mode_map_dumb) == 16, "DRM map payload size");
_Static_assert(DRM_IOCTL_MODE_CREATE_DUMB == 0xc02064b2UL, "DRM create request");
_Static_assert(DRM_IOCTL_MODE_MAP_DUMB == 0xc01064b3UL, "DRM map request");
_Static_assert(DRM_IOCTL_MODE_DESTROY_DUMB == 0xc00464b4UL, "DRM destroy request");
_Static_assert(sizeof(struct input_event) == 24, "evdev input payload size");
_Static_assert(offsetof(struct input_event, type) == 16, "evdev input type offset");
_Static_assert(EVIOCGBIT(EV_KEY, (KEY_MAX + 8) / 8) == 0x80604521UL, "evdev key bitmap request");
_Static_assert(KEY_POWER == 116 && EV_KEY == 1 && SYN_DROPPED == 3, "evdev power contract");

int main(void)
{
    puts("Offline charge dumb-buffer and evdev layouts and requests match the Fedora UAPI");
    return 0;
}
