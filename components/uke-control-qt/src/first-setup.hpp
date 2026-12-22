// SPDX-License-Identifier: MIT
#pragma once

#include <poll.h>
#include <cstddef>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
#include <cerrno>
#include <cstring>

namespace first_setup {
constexpr char socketName[] = "/run/uke-first-encryption.sock";
constexpr char complete[] = "/etc/plasma-setup-done";
constexpr char active[] = "/run/uke-hwkm-active";
constexpr char enabled[] = "/etc/uke-first-encryption";
constexpr int timeoutSeconds = 300;
constexpr int readinessTimeoutMs = 8000;
constexpr char readinessRequest[] = {0, 'S'};
constexpr char bootApprovalRequest[] = {0, 'A'};
constexpr char separatePasswords[] = {0, 'E'};


inline bool trustedFile(const char *path) {
    struct stat st{};
    return !lstat(path, &st) && S_ISREG(st.st_mode) && !st.st_uid &&
        !(st.st_mode & 0022) && st.st_nlink == 1;
}

inline bool peer(int fd, uid_t expected) {
    ucred actual{};
    socklen_t size = sizeof(actual);
    return !getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &actual, &size) &&
        size == sizeof(actual) && actual.uid == expected && actual.pid > 0;
}

inline bool ready(int fd, int timeoutMs) {
    pollfd watch{fd, POLLIN, 0};
    return poll(&watch, 1, timeoutMs) == 1 && (watch.revents & POLLIN);
}

inline bool stillOpen(int fd, int timeoutMs) {
    pollfd watch{fd, POLLIN | POLLRDHUP, 0};
    return poll(&watch, 1, timeoutMs) == 0;
}

inline bool unfinished() {
    struct stat st{};
    return lstat(complete, &st) && errno == ENOENT;
}

inline bool pending() {
    struct stat st{};
    return trustedFile(enabled) && unfinished() &&
        lstat(active, &st) && errno == ENOENT;
}
}
