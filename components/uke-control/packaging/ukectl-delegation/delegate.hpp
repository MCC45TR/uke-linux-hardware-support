// SPDX-License-Identifier: MIT
#pragma once

#include <algorithm>
#include <array>
#include <cerrno>
#include <cstring>
#include <stdexcept>
#include <string>
#include <string_view>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

extern char** environ;

namespace uke::delegate {

inline bool command(std::string_view name)
{
    constexpr std::array<std::string_view, 39> commands{
        "--self-test", "actions", "battery", "boot", "capabilities", "cdc",
        "channel", "charge", "compare", "complete", "desktop", "diagnostics",
        "display", "ethernet", "firmware", "flashlight", "hardware", "inventory",
        "led", "microphone", "multiboot", "nfc", "overview", "report", "resize",
        "rollback", "roots", "sensors", "set", "setup-cdc", "singleboot", "status",
        "support", "swap", "test", "update", "usb", "verify-root-capacity", "wake",
    };
    return std::find(commands.begin(), commands.end(), name) != commands.end();
}

inline bool raw_command(int argc, char* const argv[])
{
    if (argc != 2)
        return false;
    const std::string_view name = argv[1];
    return name == "plymouth-handoff" || name == "plymouth-handoff-recover";
}

[[noreturn]] inline void execute(const char* path, uid_t owner, char* const argv[])
{
    struct File {
        int fd;
        ~File() { if (fd >= 0) close(fd); }
    } native{open(path, O_PATH | O_NOFOLLOW | O_CLOEXEC)};

    struct stat target{};
    struct stat caller{};
    if (native.fd < 0 || fstat(native.fd, &target) != 0 ||
        !S_ISREG(target.st_mode) || target.st_uid != owner ||
        (target.st_mode & 0022) != 0 || (target.st_mode & 0111) == 0 ||
        stat("/proc/self/exe", &caller) != 0 ||
        (target.st_dev == caller.st_dev && target.st_ino == caller.st_ino))
        throw std::runtime_error("The packaged ukectl executable is unavailable");

    // Execute the same file inspected above. The original argv and environment
    // carry terminal, PolicyKit and caller context through the handoff.
    fexecve(native.fd, argv, environ);
    const int failure = errno;
    throw std::runtime_error("Cannot execute ukectl: " + std::string(std::strerror(failure)));
}

[[noreturn]] inline void execute(char* const argv[])
{
    execute("/usr/bin/ukectl", 0, argv);
}

} // namespace uke::delegate
