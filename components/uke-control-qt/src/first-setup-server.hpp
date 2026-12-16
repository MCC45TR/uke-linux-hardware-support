// SPDX-License-Identifier: MIT
#pragma once
#include "first-setup.hpp"
#include <grp.h>
#include <pwd.h>
#include <cstdio>
#include <string>

namespace first_setup {
// Only new images with Fedora's standard UID range enable this unit.
inline bool localOwner(bool created) {
    FILE *users = fopen("/etc/passwd", "re");
    if (!users) return false;
    int count = 0;
    std::string name;
    while (const auto *entry = fgetpwent(users)) {
        if (entry->pw_uid < 1000 || entry->pw_uid > 60000) continue;
        ++count;
        if (entry->pw_uid == 1000) name = entry->pw_name;
    }
    const bool ok = feof(users) && !ferror(users);
    fclose(users);
    if (!created) return ok && count == 0;
    if (!ok || count != 1 || name.empty()) return false;
    const auto *group = getgrnam("wheel");
    if (group) for (auto p = group->gr_mem; p && *p; ++p)
        if (name == *p) return true;
    return false;
}

inline bool caller(int fd) {
    sockaddr_un addr{};
    socklen_t len = sizeof(addr);
    const auto *account = getpwnam("plasma-setup");
    return account && account->pw_uid > 0 && account->pw_uid < 1000 &&
        peer(fd, account->pw_uid) && !getsockname(fd, reinterpret_cast<sockaddr *>(&addr), &len) &&
        addr.sun_family == AF_UNIX && len == offsetof(sockaddr_un, sun_path) + sizeof(socketName) &&
        !memcmp(addr.sun_path, socketName, sizeof(socketName));
}

// The client confirms enrollment explicitly. Closing the session before
// Plasma writes its completion marker cancels this single pending request.
inline ssize_t enroll(int fd, char *bytes, size_t capacity) {
    if (!caller(fd) || !pending() || !localOwner(false) || !ready(fd, 3000)) return -1;
    const ssize_t n = recv(fd, bytes, capacity, MSG_TRUNC);
    if (n < 12 || n > 511 || static_cast<size_t>(n) >= capacity || memchr(bytes, 0, n) ||
        send(fd, "1", 1, MSG_NOSIGNAL) != 1) return -1;
    for (int i = 0; i < timeoutSeconds * 4; ++i) {
        if (!stillOpen(fd, 250) || trustedFile(complete)) break;
    }
    if (!trustedFile(complete) || !trustedFile(enabled) || !localOwner(true)) return -1;
    return n;
}
}
