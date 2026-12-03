// SPDX-License-Identifier: MIT
// PolicyKit and login1 test endpoints on a private session bus.
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <systemd/sd-bus.h>

static unsigned requests;

static int check(sd_bus_message *message, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    const char *subject, *key, *sender, *action, *cancellation;
    uint32_t flags;
    assert(sd_bus_message_enter_container(message, 'r', "sa{sv}") > 0);
    assert(sd_bus_message_read(message, "s", &subject) > 0 && !strcmp(subject, "system-bus-name"));
    assert(sd_bus_message_enter_container(message, 'a', "{sv}") > 0);
    assert(sd_bus_message_enter_container(message, 'e', "sv") > 0);
    assert(sd_bus_message_read(message, "s", &key) > 0 && !strcmp(key, "name"));
    assert(sd_bus_message_enter_container(message, 'v', "s") > 0);
    assert(sd_bus_message_read(message, "s", &sender) > 0 && sender[0] == ':');
    assert(sd_bus_message_exit_container(message) >= 0);
    assert(sd_bus_message_exit_container(message) >= 0);
    assert(sd_bus_message_at_end(message, false) > 0);
    assert(sd_bus_message_exit_container(message) >= 0);
    assert(sd_bus_message_exit_container(message) >= 0);
    assert(sd_bus_message_read(message, "s", &action) > 0 && !strcmp(action, "org.senemos.uke.motion.observe"));
    assert(sd_bus_message_enter_container(message, 'a', "{ss}") > 0);
    assert(sd_bus_message_at_end(message, false) > 0);
    assert(sd_bus_message_exit_container(message) >= 0);
    assert(sd_bus_message_read(message, "us", &flags, &cancellation) > 0);
    assert(flags == 0 && !*cancellation && sd_bus_message_at_end(message, true) > 0);
    ++requests;
    assert(requests <= 2);
    return sd_bus_reply_method_return(message, "(bba{ss})", 1, (int)(requests == 2), 0);
}

static int sleep_event(sd_bus_message *message, void *data, sd_bus_error *error) {
    (void)error;
    int asleep;
    assert(sd_bus_message_read(message, "b", &asleep) > 0);
    assert(sd_bus_emit_signal(data, "/org/freedesktop/login1", "org.freedesktop.login1.Manager",
        "PrepareForSleep", "b", asleep) >= 0);
    return sd_bus_reply_method_return(message, "");
}

static int authorization_count(sd_bus_message *message, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    return sd_bus_reply_method_return(message, "u", requests);
}

int main(void) {
    sd_bus *bus = NULL;
    static const sd_bus_vtable authority[] = {
        SD_BUS_VTABLE_START(0),
        SD_BUS_METHOD("CheckAuthorization", "(sa{sv})sa{ss}us", "(bba{ss})", check, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_METHOD("AuthorizationCount", "", "u", authorization_count, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_METHOD("EmitSleep", "b", "", sleep_event, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_VTABLE_END,
    };
    assert(sd_bus_open_user(&bus) >= 0);
    assert(sd_bus_add_object_vtable(bus, NULL, "/org/freedesktop/PolicyKit1/Authority",
        "org.freedesktop.PolicyKit1.Authority", authority, bus) >= 0);
    assert(sd_bus_request_name(bus, "org.freedesktop.PolicyKit1", 0) >= 0);
    assert(sd_bus_request_name(bus, "org.freedesktop.login1", 0) >= 0);
    puts("ready");
    assert(fflush(stdout) == 0);
    for (;;) {
        const int processed = sd_bus_process(bus, NULL);
        assert(processed >= 0);
        if (!processed) assert(sd_bus_wait(bus, 1000000) >= 0);
    }
}
