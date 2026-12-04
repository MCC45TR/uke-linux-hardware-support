// SPDX-License-Identifier: MIT
// systemd manager stand-in on the private build session bus.
#include <assert.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <systemd/sd-bus.h>

static const char unit[] = "power-profiles-daemon.service";
static const char unit_path[] = "/org/freedesktop/systemd1/unit/power_2dprofiles_2ddaemon_2eservice";
static const char *const states[] = {
    "enabled", "enabled-runtime", "disabled", "static", "indirect", "linked", "linked-runtime",
    "absent", "failed", "inactive", "activating", "masked", "masked-runtime", "unknown", "restart-error",
};
static size_t next;
static unsigned phase;
static bool complete;

static int get_unit(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    assert(phase == 0 && next < sizeof(states) / sizeof(states[0]));
    const char *name;
    assert(sd_bus_message_read(request, "s", &name) > 0 && !strcmp(name, unit));
    const char *state = states[next++];
    if (!strcmp(state, "absent"))
        return sd_bus_reply_method_errorf(request, "org.freedesktop.systemd1.NoSuchUnit", "Fixture unit absent");
    if (!strcmp(state, "failed"))
        return sd_bus_reply_method_errorf(request, "org.freedesktop.DBus.Error.Failed", "Fixture manager failed");
    phase = 1;
    return sd_bus_reply_method_return(request, "o", unit_path);
}

static int property(sd_bus *bus, const char *path, const char *interface, const char *name,
                    sd_bus_message *reply, void *data, sd_bus_error *error) {
    (void)bus;
    (void)path;
    (void)interface;
    (void)data;
    (void)error;
    assert(next > 0);
    const char *state = states[next - 1];
    if (!strcmp(name, "ActiveState")) {
        assert(phase == 1);
        bool inactive = !strcmp(state, "inactive") || !strcmp(state, "activating");
        phase = inactive ? 0 : 2;
        return sd_bus_message_append(reply, "s", inactive ? state : "active");
    }
    assert(phase == 2 && !strcmp(name, "UnitFileState"));
    bool blocked = !strcmp(state, "masked") || !strcmp(state, "masked-runtime") || !strcmp(state, "unknown");
    phase = blocked ? 0 : 3;
    return sd_bus_message_append(reply, "s", !strcmp(state, "restart-error") ? "enabled" : state);
}

static int restart(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    const char *name, *mode;
    assert(phase == 3 && sd_bus_message_read(request, "ss", &name, &mode) > 0);
    assert(!strcmp(name, unit) && !strcmp(mode, "replace"));
    phase = 0;
    if (!strcmp(states[next - 1], "restart-error"))
        return sd_bus_reply_method_errorf(request, "org.freedesktop.DBus.Error.Failed", "Fixture job failed");
    return sd_bus_reply_method_return(request, "o", "/org/freedesktop/systemd1/job/7");
}

static int verify(sd_bus_message *request, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    assert(phase == 0 && next == sizeof(states) / sizeof(states[0]));
    complete = true;
    return sd_bus_reply_method_return(request, "");
}

int main(void) {
    sd_bus *bus = NULL;
    static const sd_bus_vtable manager[] = {
        SD_BUS_VTABLE_START(0),
        SD_BUS_METHOD("GetUnit", "s", "o", get_unit, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_METHOD("TryRestartUnit", "ss", "o", restart, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_METHOD("Verify", "", "", verify, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_VTABLE_END,
    };
    static const sd_bus_vtable unit_properties[] = {
        SD_BUS_VTABLE_START(0),
        SD_BUS_PROPERTY("ActiveState", "s", property, 0, 0),
        SD_BUS_PROPERTY("UnitFileState", "s", property, 0, 0),
        SD_BUS_VTABLE_END,
    };
    assert(sd_bus_open_user(&bus) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager", manager, NULL) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, unit_path,
        "org.freedesktop.systemd1.Unit", unit_properties, NULL) >= 0);
    assert(sd_bus_request_name(bus, "org.freedesktop.systemd1", 0) >= 0);
    puts("ready");
    assert(fflush(stdout) == 0);
    while (!complete) {
        const int processed = sd_bus_process(bus, NULL);
        assert(processed >= 0);
        if (!processed)
            assert(sd_bus_wait(bus, 1000000) >= 0);
    }
    assert(sd_bus_flush(bus) >= 0);
    sd_bus_unref(bus);
}
