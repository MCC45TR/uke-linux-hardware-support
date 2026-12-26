// SPDX-License-Identifier: MIT
#pragma once
#include <filesystem>
#include <fstream>
#include <stdexcept>
#include <string>

namespace usb {
namespace fs = std::filesystem;
using std::string;
inline string read(const fs::path &file) {
    std::ifstream input(file);
    string value;
    if (!std::getline(input, value) && !input.eof())
        throw std::runtime_error("USB state unavailable");
    return value;
}
inline void write(const fs::path &file, const string &value) {
    std::ofstream out;
    out.exceptions(std::ios::badbit | std::ios::failbit);
    out.open(file);
    out << value << '\n';
    out.close();
}
inline void save(const fs::path &file, const string &value) {
    write(file.string() + ".tmp", value);
    fs::rename(file.string() + ".tmp", file);
}
inline bool valid(const string &bits) {
    return bits == "00" || bits == "01" || bits == "10" || bits == "11";
}
inline bool restrictData(const string &bits, bool unlocked) {
    return bits.at(1) == '1' || (bits.at(0) == '1' && !unlocked);
}

// Keep the original bus policy across service restarts. Do not change
// individual device authorizations, USB roles, VBUS or charging limits.
struct Policy {
    fs::path sys, run;
    fs::path hubs() const { return sys / "bus/usb/devices"; }
    fs::path udc() const { return sys / "class/udc/a600000.ssusb"; }
    fs::path global() const { return sys / "module/usbcore/parameters/authorized_default"; }

    bool connected() const {
        if (fs::exists(sys / "class/typec/port0-partner")) return true;
        if (fs::exists(udc()) && read(udc() / "state") != "not attached") return true;
        for (const auto &d : fs::directory_iterator(hubs())) {
            if (!d.path().filename().string().starts_with("usb") &&
                fs::exists(d.path() / "authorized") && read(d.path() / "authorized") == "1")
                return true;
        }
        return false;
    }
    static string mode(const fs::path &path) {
        const auto value = read(path);
        if (value != "0" && value != "1" && value != "2")
            throw std::runtime_error("Unsupported USB authorization mode");
        return value;
    }
    static void change(const fs::path &path, const string &value) {
        if (mode(path) != value) write(path, value);
        if (mode(path) != value) throw std::runtime_error("USB authorization readback failed");
    }
    // Preserve only a broker-approved session on this controller. The kernel
    // rejects a fresh configuration after disconnect even before user space runs.
    bool continuing() const {
        const auto session = sys / "kernel/config/usb_gadget/uke_session";
        const auto flag = run.parent_path() / "uke-usb-session/continue";
        try {
            if (!fs::exists(flag) || read(flag) != "1" ||
                read(session / "UDC") != udc().filename().string() ||
                read(session / "single_connection") != "1") return false;
            const auto state = read(session / "session_access");
            return state == "unlocked" || state == "locked";
        } catch (const std::exception &) {
            return false;
        }
    }
    void apply(bool block, bool lockOnly = false) const {
        const auto original = run / "original";
        const auto gadget = run / "gadget";
        if (!block && !fs::exists(original)) return;
        if (!fs::exists(original)) {
            const auto initial = mode(global());
            for (const auto &d : fs::directory_iterator(hubs())) {
                const auto name = d.path().filename().string();
                if (name.starts_with("usb"))
                    save(run / name, mode(d.path() / "authorized_default"));
            }
            save(original, initial);
        }
        const auto initial = mode(original);
        if (block || mode(global()) == "0") change(global(), block ? "0" : initial);
        for (const auto &d : fs::directory_iterator(hubs())) {
            const auto name = d.path().filename().string();
            if (!name.starts_with("usb")) continue;
            const auto path = d.path() / "authorized_default";
            // Hubs created during a lock inherit zero from usbcore.
            const auto previous = fs::exists(run / name) ? mode(run / name) : initial;
            if (block || mode(path) == "0") change(path, block ? "0" : previous);
        }
        const auto function = fs::exists(udc()) ? read(udc() / "function") : "";
        if (block && lockOnly && continuing()) return;
        if (block && !function.empty()) {
            if (!fs::exists(gadget) || read(gadget) != function || read(udc() / "state") != "not attached") {
                write(udc() / "soft_connect", "disconnect");
                save(gadget, function);
            }
        } else if (fs::exists(gadget)) {
            if (!function.empty() && read(gadget) == function)
                write(udc() / "soft_connect", "connect");
            fs::remove(gadget);
        }
        if (!block) {
            for (const auto &file : fs::directory_iterator(run))
                if (file.path().filename().string().starts_with("usb")) fs::remove(file);
            fs::remove(original);
        }
    }
};
}
