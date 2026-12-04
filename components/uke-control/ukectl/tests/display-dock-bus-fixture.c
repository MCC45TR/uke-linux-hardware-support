// SPDX-License-Identifier: MIT
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <systemd/sd-bus.h>

#define MUTTER "org.gnome.Mutter.DisplayConfig"
#define PATH "/org/gnome/Mutter/DisplayConfig"
#define MONITOR "(ssss)a(siiddada{sv})a{sv}"
#define LOGICAL "iiduba(ssss)a{sv}"
#define APPLY "iiduba(ssa{sv})"
#define GET_STATE "ua(" MONITOR ")a(" LOGICAL ")a{sv}"
#define APPLY_STATE "uua(" APPLY ")a{sv}"

static uint32_t serial = 77;
static uint32_t applied;
static bool verified;
static bool leased;
static bool mirrored;

static const char *const connectors[] = { "DSI-1", "DP-1", "DP-2" };
static const char *const products[] = { "Panel", "UHD", "QHD" };
static const char *const identities[] = { "1", "2", "3" };

static void open_container(sd_bus_message *message, char type, const char *contents) {
    assert(sd_bus_message_open_container(message, type, contents) >= 0);
}

static void close_container(sd_bus_message *message) {
    assert(sd_bus_message_close_container(message) >= 0);
}

static void monitor_spec(sd_bus_message *reply, unsigned index) {
    assert(sd_bus_message_append(reply, "(ssss)", connectors[index], "Fixture",
        products[index], identities[index]) >= 0);
}

static void mode(sd_bus_message *reply, const char *id, int width, int height,
                 double refresh, bool preferred, bool current, bool interlaced) {
    open_container(reply, 'r', "siiddada{sv}");
    assert(sd_bus_message_append(reply, "siiddad", id, width, height, refresh, 1.0, 1, 1.0) >= 0);
    open_container(reply, 'a', "{sv}");
    assert(sd_bus_message_append(reply, "{sv}", "is-preferred", "b", (int)preferred) >= 0);
    assert(sd_bus_message_append(reply, "{sv}", "is-current", "b", (int)current) >= 0);
    assert(sd_bus_message_append(reply, "{sv}", "is-interlaced", "b", (int)interlaced) >= 0);
    close_container(reply);
    close_container(reply);
}

static void physical(sd_bus_message *reply, unsigned index) {
    open_container(reply, 'r', MONITOR);
    monitor_spec(reply, index);
    open_container(reply, 'a', "(siiddada{sv})");
    mode(reply, "fhd", 1920, 1080, 60, false, index == 0, false);
    if (index == 1) {
        mode(reply, "interlaced", 4096, 2160, 60, false, false, true);
        mode(reply, "uhd", 3840, 2160, 60, true, applied != 0, false);
    }
    if (index == 2)
        mode(reply, "qhd", 2560, 1440, 75, true, applied != 0, false);
    close_container(reply);
    open_container(reply, 'a', "{sv}");
    assert(sd_bus_message_append(reply, "{sv}", "is-builtin", "b", index == 0) >= 0);
    assert(sd_bus_message_append(reply, "{sv}", "is-for-lease", "b", leased && index == 2) >= 0);
    if (index == 1) {
        assert(sd_bus_message_append(reply, "{sv}", "is-underscanning", "b", 0) >= 0);
        assert(sd_bus_message_append(reply, "{sv}", "color-mode", "u", 1U) >= 0);
        assert(sd_bus_message_append(reply, "{sv}", "ignored-fixture-field", "s", "irrelevant") >= 0);
    }
    close_container(reply);
    close_container(reply);
}

static void logical(sd_bus_message *reply, unsigned index, bool primary, int x, bool clone) {
    open_container(reply, 'r', LOGICAL);
    assert(sd_bus_message_append(reply, "iidub", x, 0, 1.0, 0U, (int)primary) >= 0);
    open_container(reply, 'a', "(ssss)");
    monitor_spec(reply, index);
    if (clone)
        monitor_spec(reply, 2);
    close_container(reply);
    open_container(reply, 'a', "{sv}");
    close_container(reply);
    close_container(reply);
}

static int get_state(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    assert(sd_bus_message_get_auto_start(request) == 0);
    sd_bus_message *reply = NULL;
    assert(sd_bus_message_new_method_return(request, &reply) >= 0);
    assert(sd_bus_message_append(reply, "u", serial) >= 0);
    open_container(reply, 'a', "(" MONITOR ")");
    for (unsigned index = 0; index < 3; index++)
        physical(reply, index);
    close_container(reply);
    open_container(reply, 'a', "(" LOGICAL ")");
    if (applied) {
        logical(reply, 1, true, 0, mirrored);
        if (!mirrored)
            logical(reply, 2, false, 3840, false);
    } else {
        logical(reply, 0, true, 0, mirrored);
    }
    close_container(reply);
    open_container(reply, 'a', "{sv}");
    assert(sd_bus_message_append(reply, "{sv}", "layout-mode", "u", 1U) >= 0);
    close_container(reply);
    int result = sd_bus_send(NULL, reply, NULL);
    sd_bus_message_unref(reply);
    return result;
}

static void exit_container(sd_bus_message *message) {
    assert(sd_bus_message_exit_container(message) >= 0);
}

static void requested_monitor(sd_bus_message *message, unsigned expect) {
    int x, y, primary;
    double scale;
    uint32_t transform;
    assert(sd_bus_message_enter_container(message, 'r', APPLY) > 0);
    assert(sd_bus_message_read(message, "iidub", &x, &y, &scale, &transform, &primary) > 0);
    assert(x == (expect == 1 ? 0 : 3840) && y == 0 && scale == 1.0 && transform == 0);
    assert(primary == (expect == 1));
    assert(sd_bus_message_enter_container(message, 'a', "(ssa{sv})") > 0);
    assert(sd_bus_message_enter_container(message, 'r', "ssa{sv}") > 0);
    const char *name;
    const char *mode_id;
    assert(sd_bus_message_read(message, "ss", &name, &mode_id) > 0);
    assert(strcmp(name, connectors[expect]) == 0);
    assert(strcmp(mode_id, expect == 1 ? "uhd" : "qhd") == 0);
    assert(sd_bus_message_enter_container(message, 'a', "{sv}") > 0);
    if (expect == 1) {
        int underscan = -1;
        uint32_t color_mode = 0;
        const char *key;
        assert(sd_bus_message_read(message, "{sv}", &key, "b", &underscan) > 0);
        assert(strcmp(key, "underscanning") == 0 && underscan == 0);
        assert(sd_bus_message_read(message, "{sv}", &key, "u", &color_mode) > 0);
        assert(strcmp(key, "color-mode") == 0 && color_mode == 1);
    }
    assert(sd_bus_message_at_end(message, 0) > 0);
    for (unsigned i = 0; i < 4; i++)
        exit_container(message);
}

static int apply_state(sd_bus_message *message, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    uint32_t requested_serial, method;
    assert(sd_bus_message_get_auto_start(message) == 0);
    assert(sd_bus_message_read(message, "uu", &requested_serial, &method) > 0);
    if (requested_serial != serial)
        return sd_bus_reply_method_errorf(message, SD_BUS_ERROR_INVALID_ARGS, "Stale display serial");
    assert(sd_bus_message_enter_container(message, 'a', "(" APPLY ")") > 0);
    requested_monitor(message, 1);
    requested_monitor(message, 2);
    assert(sd_bus_message_at_end(message, 0) > 0);
    exit_container(message);
    assert(sd_bus_message_enter_container(message, 'a', "{sv}") > 0);
    assert(sd_bus_message_at_end(message, 0) > 0);
    exit_container(message);
    assert(sd_bus_message_at_end(message, 0) > 0);
    if (!verified) {
        assert(method == 0);
        verified = true;
    } else {
        assert(method == 1);
        applied++;
        serial++;
        verified = false;
    }
    return sd_bus_reply_method_return(message, "");
}

static int set_policy(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    int lease, mirror;
    assert(sd_bus_message_read(request, "bb", &lease, &mirror) > 0);
    leased = lease != 0;
    mirrored = mirror != 0;
    return sd_bus_reply_method_return(request, "");
}

static int get_environment(sd_bus *bus, const char *path, const char *interface, const char *name,
                           sd_bus_message *reply, void *data, sd_bus_error *error) {
    (void)bus;
    (void)path;
    (void)interface;
    (void)name;
    (void)data;
    (void)error;
    return sd_bus_message_append(reply, "as", 2, "SHELL=/bin/sh", "WAYLAND_DISPLAY=wayland-1");
}

static const sd_bus_vtable mutter[] = {
    SD_BUS_VTABLE_START(0),
    SD_BUS_METHOD("GetCurrentState", "", GET_STATE, get_state, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_METHOD("ApplyMonitorsConfig", APPLY_STATE, "", apply_state, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_METHOD("SetFixturePolicy", "bb", "", set_policy, SD_BUS_VTABLE_UNPRIVILEGED),
    SD_BUS_VTABLE_END
};
static const sd_bus_vtable manager[] = {
    SD_BUS_VTABLE_START(0),
    SD_BUS_PROPERTY("Environment", "as", get_environment, 0, SD_BUS_VTABLE_PROPERTY_CONST),
    SD_BUS_VTABLE_END
};

int main(void) {
    sd_bus *bus = NULL;
    assert(sd_bus_open_user(&bus) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, PATH, MUTTER, mutter, NULL) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager", manager, NULL) >= 0);
    assert(sd_bus_request_name(bus, MUTTER, 0) >= 0);
    assert(sd_bus_request_name(bus, "org.freedesktop.systemd1", 0) >= 0);
    puts("ready");
    assert(fflush(stdout) == 0);
    for (;;) {
        const int dispatched = sd_bus_process(bus, NULL);
        assert(dispatched >= 0);
        if (!dispatched)
            assert(sd_bus_wait(bus, UINT64_MAX) >= 0);
    }
}
