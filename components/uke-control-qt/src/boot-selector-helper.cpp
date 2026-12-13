// SPDX-License-Identifier: MIT
#include <array>
#include <charconv>
#include <cstdint>
#include <fcntl.h>
#include <string>
#include <string_view>
#include <sys/stat.h>
#include <sys/utsname.h>
#include <unistd.h>

namespace {
bool system_name(std::string_view text) {
    return text == "android" || text == "fedora";
}

bool decimal(std::string_view text, std::uint64_t min, std::uint64_t max) {
    if (text.empty() || (text.front() == '0' && text.size() > 1)) return false;
    std::uint64_t digits = 0;
    const auto parsed = std::from_chars(text.begin(), text.end(), digits);
    return parsed.ec == std::errc{} && parsed.ptr == text.end() && digits >= min && digits <= max;
}
} // namespace

int main(int argc, char **argv) {
    if (argc != 7 || !decimal(argv[1], 1, UINT64_MAX) ||
        (std::string_view(argv[2]) != "menu" && std::string_view(argv[2]) != "cover") ||
        !system_name(argv[3]) || !decimal(argv[4], 0, 60) || !decimal(argv[5], 0, 1) ||
        !system_name(argv[6])) return 64;
    if (geteuid() != 0) return 77;
    utsname running{};
    if (uname(&running) != 0) return 69;
    const std::string release(running.release);
    if (release.empty() || release.front() < '0' || release.front() > '9' ||
        release.find("..") != std::string::npos ||
        release.find_first_not_of("0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ._+-") != std::string::npos)
        return 69;
    auto path = "/usr/lib/modules/" + release + "/uke-boot-selector";
    const int fd = open(path.c_str(), O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) return 69;
    struct stat info{};
    if (fstat(fd, &info) == 0 && S_ISREG(info.st_mode) && info.st_uid == 0 && !(info.st_mode & 0022) &&
        (info.st_mode & S_IXUSR)) {
        char command[] = "configure-active";
        std::array<char *, 9> arguments{path.data(), command, argv[1], argv[2], argv[3], argv[4], argv[5], argv[6], nullptr};
        std::array<char *, 1> environment{nullptr};
        fexecve(fd, arguments.data(), environment.data());
    }
    close(fd);
    return 69;
}
