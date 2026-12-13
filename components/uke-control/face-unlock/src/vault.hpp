// SPDX-License-Identifier: MIT
#pragma once

#include "recognition.hpp"
#include <openssl/crypto.h>
#include <openssl/sha.h>
#include <cerrno>
#include <cstring>
#include <fcntl.h>
#include <memory>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

namespace uke::face {

constexpr std::array<char, 8> templateVersion{'U', 'K', 'E', 'F', 'A', 'C', 'E', '1'};
constexpr std::array<char, 8> passiveVersion{'U', 'K', 'E', 'F', 'A', 'C', 'E', 'P'};
using Account = std::array<unsigned char, SHA256_DIGEST_LENGTH>;
struct Record {
    std::array<char, 8> version = templateVersion;
    Account account{};
    Template samples{};
};

// Wire format of the Uke kernel's restricted face vault. Only Envelope goes to disk.
struct Envelope {
    std::array<char, 8> magic{};
    std::uint32_t uid{};
    std::array<unsigned char, 100> wrapped{};
    std::array<unsigned char, 12> nonce{};
    std::array<unsigned char, sizeof(Record)> data{};
    std::array<unsigned char, 16> tag{};
    bool operator==(const Envelope &) const = default;
};
struct VaultRequest {
    std::int32_t directory;
    std::uint32_t uid;
    Envelope record;
};
static_assert(sizeof(Record) == 1576 && std::is_trivially_copyable_v<Record>);
static_assert(sizeof(Envelope) == 1716 && sizeof(VaultRequest) == 1724);
constexpr auto seal = _IOWR(0xb9, 0x30, VaultRequest);
constexpr auto unseal = _IOWR(0xb9, 0x31, VaultRequest);

struct Secrets {
    VaultRequest request{};
    Record record{};
    Template samples{};
};

// Keep the canonical template, input samples, and kernel exchange off swap.
class Locked {
    Secrets *value = nullptr;
public:
    Locked()
    {
        void *p = mmap(nullptr, sizeof(Secrets), PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (p == MAP_FAILED)
            return;
        if (madvise(p, sizeof(Secrets), MADV_DONTDUMP) || madvise(p, sizeof(Secrets), MADV_WIPEONFORK)
            || mlock(p, sizeof(Secrets))) {
            munmap(p, sizeof(Secrets));
            return;
        }
        value = std::construct_at(static_cast<Secrets *>(p));
    }
    Locked(const Locked &) = delete;
    Locked &operator=(const Locked &) = delete;
    ~Locked()
    {
        if (value) {
            std::destroy_at(value);
            explicit_bzero(value, sizeof(Secrets));
            munmap(value, sizeof(Secrets));
        }
    }
    Secrets *get() const { return value; }
};

inline bool safeDirectory(int fd)
{
    struct stat st{};
    return fstat(fd, &st) == 0 && S_ISDIR(st.st_mode) && st.st_uid == 0 && (st.st_mode & 07777) == 0700;
}

inline int openVault()
{
    const int fd = open("/dev/uke-face-vault", O_RDWR | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    struct stat st{};
    if (fd >= 0 && (!fstat(fd, &st) && S_ISCHR(st.st_mode) && st.st_uid == 0 && (st.st_mode & 07777) == 0600))
        return fd;
    if (fd >= 0)
        close(fd);
    return -1;
}

inline bool validFor(const Record &record, const Account &account)
{
    return (record.version == templateVersion || record.version == passiveVersion)
        && CRYPTO_memcmp(record.account.data(), account.data(), account.size()) == 0 && valid(record.samples);
}

inline bool hasHeader(const Envelope &record, uid_t uid)
{
    return !memcmp(record.magic.data(), "UKESEAL1", 8) && record.uid == uid;
}

// No real templates, camera traffic or persistent files in this hardware test.
inline bool vaultTest(int vault, int directory)
{
    constexpr uid_t uid = 1000;
    VaultRequest probe{directory, uid, {}};
    probe.record.data.fill(0xa5);
    const auto plain = probe.record.data;
    if (ioctl(vault, seal, &probe) || !hasHeader(probe.record, uid) || probe.record.data == plain)
        return false;
    const auto first = probe.record;
    if (ioctl(vault, unseal, &probe) || probe.record.data != plain || ioctl(vault, seal, &probe)
        || first.wrapped == probe.record.wrapped || first.data == probe.record.data)
        return false;
    const auto reject = [&](VaultRequest request) {
        const auto before = request.record;
        return ioctl(vault, unseal, &request) < 0 && errno == EBADMSG && request.record == before;
    };
    probe.record = first;
    probe.record.tag[0] ^= 1;
    if (!reject(probe))
        return false;
    probe.record = first;
    probe.record.data.back() ^= 1;
    if (!reject(probe))
        return false;
    probe.record = first;
    probe.record.nonce[0] ^= 1;
    if (!reject(probe))
        return false;
    probe.record = first;
    probe.record.uid = ++probe.uid;
    if (!reject(probe))
        return false;
    probe = {directory, uid, first};
    return ioctl(vault, unseal, &probe) == 0 && probe.record.data == plain;
}
}
