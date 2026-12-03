// SPDX-License-Identifier: MIT
#include <linux/loop.h>
#include <stddef.h>
_Static_assert(sizeof(struct loop_info64) == 232, "loop_info64 size");
_Static_assert(sizeof(struct loop_config) == 304, "loop_config size");
_Static_assert(offsetof(struct loop_info64, lo_offset) == 24, "loop offset");
_Static_assert(offsetof(struct loop_info64, lo_sizelimit) == 32, "loop size limit");
_Static_assert(offsetof(struct loop_info64, lo_flags) == 52, "loop flags");
_Static_assert((LO_FLAGS_READ_ONLY | LO_FLAGS_AUTOCLEAR) == 5, "read-only autoclear flags");
_Static_assert(LOOP_CTL_GET_FREE == 0x4c82 && LOOP_GET_STATUS64 == 0x4c05 && LOOP_CONFIGURE == 0x4c0a, "loop requests");
