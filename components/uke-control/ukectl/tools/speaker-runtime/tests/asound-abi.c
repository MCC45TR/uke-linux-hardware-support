// SPDX-License-Identifier: GPL-2.0-only
#include <alsa/asoundlib.h>

_Static_assert(SND_CTL_READONLY == 4, "read-only flag");
_Static_assert(SND_CTL_ELEM_IFACE_MIXER == 2, "mixer interface");
_Static_assert(SND_CTL_ELEM_TYPE_ENUMERATED == 3, "enumerated element");
_Static_assert(SND_CTL_ELEM_TYPE_BYTES == 4, "byte element");
