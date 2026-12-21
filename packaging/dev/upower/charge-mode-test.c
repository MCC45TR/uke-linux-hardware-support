// SPDX-License-Identifier: LGPL-2.0-or-later
#include <glib.h>
#include "up-types.h"
#include "charge-mode.inc"

int main(void)
{
        const struct { UpDeviceState state; const char *type, *mode; } cases[] = {
                { UP_DEVICE_STATE_CHARGING, "Fast", "fast" },
                { UP_DEVICE_STATE_CHARGING, "Turbo", "turbo" },
                { UP_DEVICE_STATE_CHARGING, "Trickle", "trickle" },
                { UP_DEVICE_STATE_CHARGING, "Standard", "standard" },
                { UP_DEVICE_STATE_CHARGING, "N/A", "charging" },
                { UP_DEVICE_STATE_CHARGING, "45W", "charging" },
                { UP_DEVICE_STATE_CHARGING, "PD", "charging" },
                { UP_DEVICE_STATE_CHARGING, NULL, "charging" },
                { UP_DEVICE_STATE_DISCHARGING, "Turbo", "discharging" },
                { UP_DEVICE_STATE_FULLY_CHARGED, "Fast", "full" },
                { UP_DEVICE_STATE_PENDING_CHARGE, "Fast", "not-charging" },
                { UP_DEVICE_STATE_UNKNOWN, "Turbo", "unknown" },
        };
        for (gsize i = 0; i < G_N_ELEMENTS(cases); ++i)
                g_assert_cmpstr(uke_charge_mode(cases[i].state, cases[i].type), ==, cases[i].mode);
        g_print("Charge mode checks passed\n");
        return 0;
}
