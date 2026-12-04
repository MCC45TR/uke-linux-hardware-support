// SPDX-License-Identifier: MIT
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <systemd/sd-bus.h>

#define UPOWER "org.freedesktop.UPower"
#define UPOWER_PATH "/org/freedesktop/UPower"
#define BACKLIGHT "org.freedesktop.UPower.KbdBacklight"
#define BACKLIGHT_PATH UPOWER_PATH "/KbdBacklight"
#define OWN_LIGHT BACKLIGHT_PATH "/pogo"
#define OTHER_LIGHT BACKLIGHT_PATH "/other"
#define POWERDEVIL "org.kde.Solid.PowerManagement"
#define POWERDEVIL_PATH "/org/kde/Solid/PowerManagement"
#define POWERDEVIL_ACTION POWERDEVIL ".Actions.KeyboardBrightnessControl"
#define POWERDEVIL_ACTION_PATH POWERDEVIL_PATH "/Actions/KeyboardBrightnessControl"

static bool attached = true;
static bool brightness_unavailable;
static unsigned refresh_count;
static int powerdevil_max;

static int objects(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    assert(sd_bus_message_get_auto_start(request) == 0);
    if (attached)
        return sd_bus_reply_method_return(request, "ao", 2, OWN_LIGHT, OTHER_LIGHT);
    return sd_bus_reply_method_return(request, "ao", 1, OTHER_LIGHT);
}

static int brightness(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    assert(sd_bus_message_get_auto_start(request) == 0);
    if (brightness_unavailable)
        return sd_bus_reply_method_errorf(request, SD_BUS_ERROR_FAILED, "Brightness unavailable");
    return sd_bus_reply_method_return(request, "i", attached ? 100 : 50);
}

static int property(sd_bus *bus, const char *path, const char *interface, const char *name,
                    sd_bus_message *reply, void *data, sd_bus_error *error) {
    (void)bus;
    (void)interface;
    (void)name;
    (void)data;
    (void)error;
    return sd_bus_message_append(reply, "s", strcmp(path, OWN_LIGHT) == 0
        ? "/sys/devices/fixture/leds/uke-pogo::kbd_backlight"
        : "/sys/devices/fixture/leds/other::kbd_backlight");
}

static int supports_action(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    const char *action;
    assert(sd_bus_message_get_auto_start(request) == 0);
    assert(sd_bus_message_read(request, "s", &action) > 0);
    assert(strcmp(action, "KeyboardBrightnessControl") == 0);
    return sd_bus_reply_method_return(request, "b", powerdevil_max > 0);
}

static int current_max(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    assert(sd_bus_message_get_auto_start(request) == 0);
    return sd_bus_reply_method_return(request, "i", powerdevil_max);
}

static int restart(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    const char *unit;
    const char *mode;
    assert(sd_bus_message_get_auto_start(request) == 0);
    assert(sd_bus_message_read(request, "ss", &unit, &mode) > 0);
    assert(strcmp(unit, "plasma-powerdevil.service") == 0);
    assert(strcmp(mode, "replace") == 0);
    refresh_count++;
    powerdevil_max = attached ? 100 : 50;
    return sd_bus_reply_method_return(request, "o", "/org/freedesktop/systemd1/job/1");
}

static int fixture_control(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    const char *method = sd_bus_message_get_member(request);
    if (strcmp(method, "RefreshCount") == 0)
        return sd_bus_reply_method_return(request, "u", refresh_count);
    if (strcmp(method, "DetachWithOtherKeyboard") == 0) {
        attached = false;
    } else {
        int value;
        assert(strcmp(method, "FailBrightness") == 0);
        assert(sd_bus_message_read(request, "b", &value) > 0);
        brightness_unavailable = value != 0;
    }
    return sd_bus_reply_method_return(request, "");
}

static const sd_bus_vtable upower[] = {
    SD_BUS_VTABLE_START(0),
    SD_BUS_METHOD("EnumerateKbdBacklights", "", "ao", objects, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_METHOD("RefreshCount", "", "u", fixture_control, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_METHOD("DetachWithOtherKeyboard", "", "", fixture_control, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_METHOD("FailBrightness", "b", "", fixture_control, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_VTABLE_END
};
static const sd_bus_vtable backlight[] = {
    SD_BUS_VTABLE_START(0),
    SD_BUS_METHOD("GetMaxBrightness", "", "i", brightness, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_VTABLE_END
};
static const sd_bus_vtable child[] = {
    SD_BUS_VTABLE_START(0),
    SD_BUS_PROPERTY("NativePath", "s", property, 0, SD_BUS_VTABLE_PROPERTY_CONST),
    SD_BUS_VTABLE_END
};
static const sd_bus_vtable powerdevil[] = {
    SD_BUS_VTABLE_START(0),
    SD_BUS_METHOD("isActionSupported", "s", "b", supports_action, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_VTABLE_END
};
static const sd_bus_vtable action[] = {
    SD_BUS_VTABLE_START(0),
    SD_BUS_METHOD("keyboardBrightnessMax", "", "i", current_max, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_VTABLE_END
};
static const sd_bus_vtable manager[] = {
    SD_BUS_VTABLE_START(0),
    SD_BUS_METHOD("TryRestartUnit", "ss", "o", restart, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_VTABLE_END
};

int main(void) {
    sd_bus *bus = NULL;
    assert(sd_bus_open_user(&bus) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, UPOWER_PATH, UPOWER, upower, NULL) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, BACKLIGHT_PATH, BACKLIGHT, backlight, NULL) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, OWN_LIGHT, BACKLIGHT, child, NULL) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, OTHER_LIGHT, BACKLIGHT, child, NULL) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, POWERDEVIL_PATH, POWERDEVIL, powerdevil, NULL) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, POWERDEVIL_ACTION_PATH, POWERDEVIL_ACTION, action, NULL) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager", manager, NULL) >= 0);
    assert(sd_bus_request_name(bus, UPOWER, 0) >= 0);
    assert(sd_bus_request_name(bus, POWERDEVIL, 0) >= 0);
    assert(sd_bus_request_name(bus, "org.freedesktop.systemd1", 0) >= 0);
    puts("ready");
    assert(fflush(stdout) == 0);
    for (;;) {
        const int dispatched = sd_bus_process(bus, NULL);
        assert(dispatched >= 0);
        if (dispatched == 0)
            assert(sd_bus_wait(bus, UINT64_MAX) >= 0);
    }
}
