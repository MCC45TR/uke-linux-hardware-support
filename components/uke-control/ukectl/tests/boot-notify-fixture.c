// SPDX-License-Identifier: MIT
// Private session-bus fixture. No system-bus access or device commands.
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>
#include <systemd/sd-bus.h>

static const char service[] = "org.freedesktop.Notifications";
static const char path[] = "/org/freedesktop/Notifications";
static unsigned calls, throttled;
static bool finished;

static void action(sd_bus_message *message, const char *key, const char *label) {
    const char *value, *text;
    assert(sd_bus_message_read(message, "ss", &value, &text) > 0);
    assert(strcmp(value, key) == 0 && strcmp(text, label) == 0);
}

static int notification(sd_bus_message *message, void *data, sd_bus_error *error) {
    (void)data;
    (void)error;
    const bool charge = calls >= 5;
    const bool approved = calls == 0 || calls == 4;
    const bool short_notice = approved || calls == 6;
    const bool resident = !approved && !charge;
    const char *app, *icon, *title, *body, *key;
    uint32_t replacement;
    uint8_t urgency;
    int32_t timeout;
    assert(calls <= 6);
    assert(sd_bus_message_read(message, "susss", &app, &replacement, &icon, &title, &body) > 0);
    assert(strcmp(app, "Uke Control") == 0);
    assert(replacement == (calls == 5 ? 9U : calls == 6 ? 47U : 0U));
    assert(strcmp(icon, approved ? "dialog-information" : "dialog-warning") == 0);
    assert(strcmp(title, charge ? "Charging notice" : approved ? "Kernel approved" : "Kernel boot checks failed") == 0);
    static const char *const bodies[] = {
        "Kernel 7.3.6-18-unstable in slot a passed its first-boot checks.",
        "Kernel 7.3.6-18-unstable in slot a failed its first-boot checks. Automatic fallback is pending.",
        "Kernel 7.3.6-18-unstable in slot a failed its first-boot checks. The device has already restarted.",
        "Kernel 7.3.6-18-unstable in slot a failed its first-boot checks.",
        "Kernel 7.3.6-18-unstable in slot a was marked successful.",
        "Check the adapter", "Check the adapter",
    };
    assert(strcmp(body, bodies[calls]) == 0);

    assert(sd_bus_message_enter_container(message, 'a', "s") > 0);
    if (resident) {
        if (calls != 2) action(message, "reboot", "Reboot now");
        action(message, "dismiss", "Dismiss");
        if (calls == 1) action(message, "accept", "Set as successful");
    }
    assert(sd_bus_message_at_end(message, false) > 0 && sd_bus_message_exit_container(message) > 0);
    assert(sd_bus_message_enter_container(message, 'a', "{sv}") > 0);
    assert(sd_bus_message_enter_container(message, 'e', "sv") > 0 && sd_bus_message_read(message, "s", &key) > 0);
    assert(strcmp(key, "urgency") == 0 && sd_bus_message_enter_container(message, 'v', "y") > 0);
    assert(sd_bus_message_read(message, "y", &urgency) > 0 && urgency == (short_notice ? 1 : 2));
    assert(sd_bus_message_exit_container(message) > 0 && sd_bus_message_exit_container(message) > 0);
    if (resident) {
        int enabled;
        assert(sd_bus_message_enter_container(message, 'e', "sv") > 0 && sd_bus_message_read(message, "s", &key) > 0);
        assert(strcmp(key, "resident") == 0 && sd_bus_message_enter_container(message, 'v', "b") > 0);
        assert(sd_bus_message_read(message, "b", &enabled) > 0 && enabled);
        assert(sd_bus_message_exit_container(message) > 0 && sd_bus_message_exit_container(message) > 0);
    }
    assert(sd_bus_message_at_end(message, false) > 0 && sd_bus_message_exit_container(message) > 0);
    assert(sd_bus_message_read(message, "i", &timeout) > 0 && timeout == (short_notice ? 8000 : 0));
    assert(sd_bus_message_at_end(message, false) > 0);
    if (calls == 1 && throttled == 0) {
        ++throttled;
        return sd_bus_reply_method_errorf(message,
            "org.freedesktop.Notifications.Error.ExcessNotificationGeneration", "Duplicate notification");
    }
    return sd_bus_reply_method_return(message, "u", 42U + calls++);
}

static int close_notification(sd_bus_message *message, void *data, sd_bus_error *error) {
    (void)error;
    sd_bus *bus = data;
    uint32_t id;
    assert(calls == 7 && throttled == 1);
    assert(sd_bus_message_read(message, "u", &id) > 0 && id == 43);
    assert(sd_bus_emit_signal(bus, path, service, "ActionInvoked", "us", 42U, "reboot") >= 0);
    assert(sd_bus_emit_signal(bus, path, service, "ActionInvoked", "us", 43U, "accept") >= 0);
    assert(sd_bus_emit_signal(bus, path, service, "NotificationClosed", "uu", 43U, 2U) >= 0);
    finished = true;
    return sd_bus_reply_method_return(message, "");
}

int main(void) {
    sd_bus *bus = NULL;
    sd_bus_slot *slot = NULL;
    static const sd_bus_vtable table[] = {
        SD_BUS_VTABLE_START(0),
        SD_BUS_METHOD("Notify", "susssasa{sv}i", "u", notification, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_METHOD("CloseNotification", "u", "", close_notification, SD_BUS_VTABLE_UNPRIVILEGED),
        SD_BUS_SIGNAL("ActionInvoked", "us", 0),
        SD_BUS_SIGNAL("NotificationClosed", "uu", 0),
        SD_BUS_VTABLE_END,
    };
    assert(sd_bus_open_user(&bus) >= 0);
    assert(sd_bus_add_object_vtable(bus, &slot, path, service, table, bus) >= 0);
    usleep(35000);
    assert(sd_bus_request_name(bus, service, 0) >= 0);
    while (!finished) {
        int processed = sd_bus_process(bus, NULL);
        assert(processed >= 0);
        if (!processed) assert(sd_bus_wait(bus, 2000000) >= 0);
    }
    assert(sd_bus_flush(bus) >= 0);
    sd_bus_slot_unref(slot);
    sd_bus_unref(bus);
}
