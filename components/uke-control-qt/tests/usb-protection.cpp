// SPDX-License-Identifier: MIT
#include "../src/usb-protection.hpp"
#include <cstdlib>

int main() {
    using namespace usb;
    char tmp[] = "/tmp/uke-usb-test.XXXXXX";
    if (!mkdtemp(tmp)) return 1;
    const fs::path dir(tmp);
    struct Cleanup { fs::path dir; ~Cleanup() { fs::remove_all(dir); } } cleanup{dir};
    const Policy p{dir/"sys", dir/"run"};
    auto check = [](bool ok) { if (!ok) throw std::runtime_error("USB policy assertion"); };
    check(valid("00") && !valid("") && !valid("1/") && !valid("12"));
    for (bool unlocked : {true, false}) {
        check(!restrictData("00", unlocked));
        check(restrictData("01", unlocked) && restrictData("11", unlocked));
        check(restrictData("10", unlocked) != unlocked);
    }
    for (const auto &path : {p.run, p.global().parent_path(), p.hubs()/"usb1",
        p.hubs()/"usb2", p.hubs()/"1-2", p.udc()}) fs::create_directories(path);
    write(p.global(), "1");
    const auto a = p.hubs()/"usb1/authorized_default";
    const auto b = p.hubs()/"usb2/authorized_default";
    const auto c = p.hubs()/"usb3/authorized_default";
    const auto active = p.hubs()/"1-2/authorized";
    write(a, "2"); write(b, "0"); write(active, "1");
    write(p.udc()/"function", ""); write(p.udc()/"state", "not attached");
    check(p.connected());
    p.apply(true);
    check(read(p.global()) == "0" && read(a) == "0" && read(b) == "0" && read(active) == "1");
    fs::create_directories(c.parent_path()); write(c, "0");
    write(p.udc()/"function", "serial");
    p.apply(true);
    check(read(p.udc()/"soft_connect") == "disconnect");
    p.apply(false);
    check(read(p.global()) == "1" && read(a) == "2" && read(b) == "0" && read(c) == "1");
    check(read(p.udc()/"soft_connect") == "connect");
    const auto session = p.sys / "kernel/config/usb_gadget/uke_session";
    const auto flag = p.run.parent_path() / "uke-usb-session/continue";
    fs::create_directories(session);
    fs::create_directories(flag.parent_path());
    write(flag, "1");
    write(session/"UDC", "a600000.ssusb");
    write(session/"single_connection", "1");
    write(session/"session_access", "unlocked");
    write(p.udc()/"function", "composite");
    p.apply(true, true);
    check(read(p.udc()/"soft_connect") == "connect" && read(a) == "0");
    write(session/"session_access", "locked");
    p.apply(true, true);
    check(read(p.udc()/"soft_connect") == "connect");
    p.apply(true, false);
    check(read(p.udc()/"soft_connect") == "disconnect");
    p.apply(false);
    write(session/"session_access", "expired");
    p.apply(true, true);
    check(read(p.udc()/"soft_connect") == "disconnect");
    p.apply(false);
    write(session/"session_access", "unlocked");
    fs::remove(flag);
    p.apply(true, true);
    check(read(p.udc()/"soft_connect") == "disconnect");
    p.apply(false);
    write(p.udc()/"function", "");
    write(active, "0"); check(!p.connected());
    p.apply(false);
    write(p.global(), "0"); p.apply(true); p.apply(false);
    check(read(p.global()) == "0" && read(b) == "0");
    write(a, "bad");
    try { p.apply(true); } catch (const std::runtime_error &) { return 0; }
    return 1;
}
