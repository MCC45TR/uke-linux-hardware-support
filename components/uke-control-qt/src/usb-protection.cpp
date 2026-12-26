// SPDX-License-Identifier: MIT
#include "usb-protection.hpp"
#include <systemd/sd-bus.h>
#include <systemd/sd-daemon.h>
#include <systemd/sd-device.h>
#include <systemd/sd-event.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <fcntl.h>
#include <sys/wait.h>
#include <unistd.h>
#include <iostream>

namespace {
using namespace usb;
const Policy policy{"/sys", "/run/uke-usb-policy"};
const fs::path options = "/var/lib/uke-usb-policy/options";
constexpr auto login = "org.freedesktop.login1";
constexpr auto session = "org.freedesktop.login1.Session";
constexpr auto unit = "uke-usb-protection.service";

bool board() {
    std::ifstream dt("/proc/device-tree/compatible");
    string id;
    bool uke = false, soc = false;
    while (std::getline(dt, id, '\0')) {
        uke |= id == "xiaomi,uke";
        soc |= id == "qcom,sm7675";
    }
    return uke && soc;
}
bool unlocked(sd_bus *bus) {
    sd_bus_message *reply = nullptr;
    if (sd_bus_get_property(bus, login, "/org/freedesktop/login1/seat/seat0",
        "org.freedesktop.login1.Seat", "ActiveSession", nullptr, &reply, "(so)") < 0)
        return false;
    const char *id = nullptr, *path = nullptr;
    int locked = 1, active = 0;
    char *kind = nullptr;
    const bool ok = sd_bus_message_read(reply, "(so)", &id, &path) > 0 && *id &&
        sd_bus_get_property_string(bus, login, path, session, "Class", nullptr, &kind) >= 0 &&
        string(kind) == "user" &&
        sd_bus_get_property_trivial(bus, login, path, session, "Active", nullptr, 'b', &active) >= 0 && active &&
        sd_bus_get_property_trivial(bus, login, path, session, "LockedHint", nullptr, 'b', &locked) >= 0 && !locked;
    free(kind);
    sd_bus_message_unref(reply);
    return ok;
}

struct Monitor {
    string bits;
    sd_bus *query = nullptr;
    sd_event *loop = nullptr;
    bool refresh() const {
        try {
            policy.apply(restrictData(bits, bits == "10" && unlocked(query)), bits == "10");
            return true;
        } catch (const std::exception &e) {
            std::cerr << e.what() << '\n';
            return false;
        }
    }
    void update() const {
        if (!refresh()) sd_event_exit(loop, 1);
    }
};

int run(const string &bits) {
    Monitor watch{bits};
    sd_device_monitor *devices = nullptr;
    sd_bus *signals = nullptr;
    if (sd_event_default(&watch.loop) < 0 || sd_bus_open_system(&signals) < 0 ||
        sd_bus_open_system(&watch.query) < 0 || sd_bus_attach_event(signals, watch.loop, 0) < 0 ||
        sd_bus_set_exit_on_disconnect(signals, 1) < 0) return 1;
    auto changed = [](sd_bus_message *, void *u, sd_bus_error *) -> int {
        static_cast<Monitor *>(u)->update(); return 0;
    };
    if (bits == "10" && (sd_bus_add_match(signals, nullptr,
        "type='signal',sender='org.freedesktop.login1',path_namespace='/org/freedesktop/login1'",
        changed, &watch) < 0 || sd_bus_add_match(signals, nullptr,
        "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.login1'",
        changed, &watch) < 0)) return 1;
    if (sd_device_monitor_new(&devices) < 0 ||
        sd_device_monitor_filter_add_match_subsystem_devtype(devices, "usb", "usb_device") < 0 ||
        sd_device_monitor_filter_add_match_subsystem_devtype(devices, "udc", nullptr) < 0 ||
        sd_device_monitor_filter_add_match_subsystem_devtype(devices, "gadget", nullptr) < 0 ||
        sd_device_monitor_attach_event(devices, watch.loop) < 0 ||
        sd_device_monitor_start(devices, [](sd_device_monitor *, sd_device *, void *u) -> int {
            static_cast<Monitor *>(u)->update(); return 0;
        }, &watch) < 0 || !watch.refresh()) return 1;
    sd_notify(0, "READY=1");
    return sd_event_loop(watch.loop) == 0 ? 0 : 1;
}

bool systemctl(const char *action, const char *service) {
    const auto pid = fork();
    if (!pid) {
        execl("/usr/bin/systemctl", "systemctl", "--quiet", action, service, nullptr);
        _exit(127);
    }
    int status;
    return pid > 0 && waitpid(pid, &status, 0) == pid && WIFEXITED(status) && !WEXITSTATUS(status);
}
int configure(const string &previous, const string &next) {
    if (next[1] == '1' && previous[1] != '1' && policy.connected()) return 75;
    if (next != "00" && systemctl("is-active", "usbguard.service")) return 76;
    if (previous == "00" && next != "00" && fs::exists(policy.udc()) && !read(policy.udc() / "function").empty())
        return 75;
    fs::create_directories(options.parent_path());
    save(options, next);
    if (next == "00") {
        if (!systemctl("stop", unit)) { save(options, previous); return 1; }
        policy.apply(false);
        fs::remove(options);
        return 0;
    }
    if (systemctl("restart", unit)) return 0;
    save(options, previous);
    if (previous == "00") {
        systemctl("stop", unit);
        policy.apply(false);
        fs::remove(options);
    } else systemctl("restart", unit);
    return 1;
}
}

int main(int argc, char **argv) try {
    if (argc < 2) return 64;
    const std::string command = argv[1];
    if (!board()) return 69;
    if (argc == 2 && command == "status") {
        const auto bits = fs::exists(options) ? read(options) : "00";
        if (!valid(bits)) return 1;
        std::cout << bits << ' ' << Policy::mode(policy.global()) << ' '
                  << (bits == "00" || systemctl("is-active", unit)) << '\n';
        return 0;
    }
    if (geteuid()) return 77;
    umask(0022);
    if (argc == 2 && command == "monitor" && !getenv("PKEXEC_UID")) {
        const auto bits = read(options);
        return valid(bits) && bits != "00" ? run(bits) : 64;
    }
    if (argc != 4 || command != "set" || !valid(argv[2]) || !valid(argv[3])) return 64;
    const int lock = open("/run/uke-usb-protection.lock", O_CREAT|O_CLOEXEC|O_RDWR|O_NOFOLLOW, 0600);
    if (lock < 0 || flock(lock, LOCK_EX | LOCK_NB)) return 75;
    const auto old = fs::exists(options) ? read(options) : "00";
    if (old != argv[2]) return 75;
    return configure(old, argv[3]);
} catch (const std::exception &e) {
    std::cerr << e.what() << '\n';
    return 1;
}
