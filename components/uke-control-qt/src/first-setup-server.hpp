// SPDX-License-Identifier: MIT
#pragma once
#include "first-setup.hpp"
#include <grp.h>
#include <fcntl.h>
#include <sys/file.h>
#include <pwd.h>
#include <cstdio>
#include <cuchar>
#include <locale.h>
#include <string_view>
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

template<size_t N>
inline bool caller(int fd, const char (&name)[N]) {
    sockaddr_un addr{};
    socklen_t len = sizeof(addr);
    const auto *account = getpwnam("plasma-setup");
    return account && account->pw_uid > 0 && account->pw_uid < 1000 &&
        peer(fd, account->pw_uid) && !getsockname(fd, reinterpret_cast<sockaddr *>(&addr), &len) &&
        addr.sun_family == AF_UNIX && len == offsetof(sockaddr_un, sun_path) + N &&
        !memcmp(addr.sun_path, name, N);
}

inline bool caller(int fd) {
    return caller(fd, socketName);
}

inline int setupOperationLock() {
    const int fd = open("/run/uke-first-setup-operation.lock",
                        O_WRONLY | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600);
    if (fd < 0) return -1;
    struct stat st{};
    if (fstat(fd, &st) || !S_ISREG(st.st_mode) || st.st_uid != 0 || st.st_nlink != 1 ||
        (st.st_mode & 0022) || flock(fd, LOCK_EX | LOCK_NB)) {
        close(fd);
        return -1;
    }
    return fd;
}

inline bool authorized(int fd) {
    return caller(fd) && pending() && localOwner(false);
}

inline ssize_t receive(int fd, char *bytes, size_t capacity) {
    if (!ready(fd, 3000)) return -1;
    const auto length = recv(fd, bytes, capacity, MSG_TRUNC);
    return length > 0 && static_cast<size_t>(length) < capacity ? length : -1;
}

inline bool validRecovery(std::string_view password, size_t minimum = 12, size_t maximum = 511) {
    if (password.size() < minimum || password.size() > 511) return false;
    const locale_t utf8 = newlocale(LC_CTYPE_MASK, "C.UTF-8", nullptr);
    if (!utf8) return false;
    const locale_t previous = uselocale(utf8);
    if (!previous) {
        freelocale(utf8);
        return false;
    }
    std::mbstate_t state{};
    size_t characters = 0;
    while (!password.empty()) {
        const size_t width = std::mbrtoc32(nullptr, password.data(), password.size(), &state);
        if (width == 0 || width > password.size()) break;
        password.remove_prefix(width);
        ++characters;
    }
    uselocale(previous);
    freelocale(utf8);
    return password.empty() && characters >= minimum && characters <= maximum;
}

// The setup account is created only when Plasma completes the wizard.
inline bool finishEnrollment(int fd) {
    if (send(fd, "1", 1, MSG_NOSIGNAL) != 1) return false;
    for (int i = 0; i < timeoutSeconds * 4; ++i) {
        if (!stillOpen(fd, 250) || trustedFile(complete)) break;
    }
    return trustedFile(complete) && trustedFile(enabled) && localOwner(true);
}
}
