// SPDX-License-Identifier: MIT
#include "../src/first-setup-server.hpp"
#include "../src/first-setup-apps.hpp"
#include <array>
#include <cstdio>
int main() {
    using namespace first_setup;
    if (!validRecovery("fixture-only") || !validRecovery("αβγδεζηθικλμ") ||
        validRecovery("short6") || validRecovery("αβγδεζ") ||
        !validRecovery("short6", 6) || !validRecovery("αβγδεζ", 6) || validRecovery("short", 6) ||
        !validRecovery("αβγδεζηθικλμαβγδεζηθικλμ", 12, 24) ||
        validRecovery("αβγδεζηθικλμαβγδεζηθικλμν", 12, 24) ||
        validRecovery("valid-length-\xff") ||
        validRecovery(std::string_view("valid-length-\0tail", 18))) return 6;
    if (validApplicationSelection(0) || validApplicationSelection(1u << 30) ||
        validApplicationSelection(1u << 31) || !selectedPackages(1u << 30).empty() ||
        !repositoryPackages(0).empty()) return 7;
    std::array<std::uint32_t, applications.size() + 3> masks{applicationMask, 5, 0x15555555};
    for (unsigned i = 0; i < applications.size(); ++i) masks[i + 3] = 1u << i;
    for (const auto mask : masks) {
        if (decodeApplicationSelection(encodeApplicationSelection(mask)) != mask) return 8;
        const auto packages = selectedPackages(mask);
        const auto repos = repositoryPackages(mask);
        size_t index = 0;
        for (unsigned i = 0; i < applications.size(); ++i) {
            if (mask & (1u << i)) {
                if (index >= packages.size() || std::string_view(packages[index++]) != applications[i].package)
                    return 8;
            }
        }
        if (index != packages.size() || repos.size() != static_cast<size_t>(bool(mask & 1u) + bool(mask & 4u)))
            return 9;
    }
    int channel[2]{};
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, channel)) return 1;
    std::array<char,4097> buf{};
    if (!peer(channel[0], getuid()) || peer(channel[0], getuid()+1) ||
        authorized(channel[0]) ||
        !stillOpen(channel[0], 1) || ready(channel[0], 1)) return 2;
    if (send(channel[1], "X", 1, MSG_NOSIGNAL) != 1 ||
        !ready(channel[0], 50) || stillOpen(channel[0], 1)) return 3;
    if (receive(channel[0], buf.data(), buf.size()) != 1 || buf[0] != 'X') return 4;
    close(channel[1]);
    if (stillOpen(channel[0], 50)) return 5;
    close(channel[0]);
    puts("First setup refuses unrelated sockets and detects cancellation");
}
