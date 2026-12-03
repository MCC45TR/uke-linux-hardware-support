// SPDX-License-Identifier: MIT

#include <assert.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <systemd/sd-bus.h>
#include <systemd/sd-bus-vtable.h>
#include "uke-rgb.h"

_Static_assert(sizeof(sd_bus_vtable) == 56, "sd-bus vtable size");
_Static_assert(offsetof(sd_bus_vtable, x) == 8, "sd-bus union offset");
_Static_assert(offsetof(sd_bus_vtable, x.method.handler) == 32, "sd-bus callback offset");
_Static_assert(offsetof(sd_bus_vtable, x.method.names) == 48, "sd-bus names offset");
_Static_assert(sizeof(struct uke_rgb_status) == 56 && sizeof(struct uke_rgb_color) == 16, "Uke RGB struct sizes");
_Static_assert(UKE_RGB_STATUS == 0x8038b700U && UKE_RGB_SET == 0x4010b701U, "Uke RGB ioctl payloads");
_Static_assert(UKE_RGB_TEST_COLORS == 0xb702U && UKE_RGB_AUTOMATIC == 0xb703U, "Uke RGB ioctl commands");
_Static_assert(SD_BUS_CREDS_EUID == (1ULL << 4), "sd-bus EUID credential bit");

int main(void) {
    const sd_bus_vtable start = SD_BUS_VTABLE_START(0);
    const sd_bus_vtable method = SD_BUS_METHOD("Status", "", "s", NULL, SD_BUS_VTABLE_UNPRIVILEGED);
    const sd_bus_vtable end = SD_BUS_VTABLE_END;
    uint64_t bits;
    memcpy(&bits, &start, sizeof(bits));
    assert(bits == '<' && start.x.start.features == 1);
    memcpy(&bits, &method, sizeof(bits));
    assert(bits == (('M') | (1ULL << 10)));
    memcpy(&bits, &end, sizeof(bits));
    assert(bits == '>');
}
