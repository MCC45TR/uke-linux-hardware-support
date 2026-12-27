// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <openssl/pem.h>
#include <openssl/x509.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <array>
#include <cstdio>
#include <cstdlib>
#include <memory>
#include <string>

namespace openauto_identity {
struct File {
    int fd;
    ~File() { if (fd >= 0) close(fd); }
    bool privateFile(bool directory) const {
        struct stat st{};
        return fd >= 0 && !fstat(fd, &st) && st.st_uid == getuid()
            && (directory ? S_ISDIR(st.st_mode) : S_ISREG(st.st_mode) && st.st_nlink == 1)
            && (st.st_mode & 077) == 0;
    }
};

inline std::string contents(const char *name) {
    File file{open(name, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK)};
    if (!file.privateFile(false)) return {};
    std::array<char, 32769> bytes{};
    const auto size = read(file.fd, bytes.data(), bytes.size());
    std::string value;
    if (size > 0 && static_cast<size_t>(size) < bytes.size())
        value.assign(bytes.data(), size);
    OPENSSL_cleanse(bytes.data(), bytes.size());
    return value;
}

struct Identity {
    std::string certificate, key;
    ~Identity() { OPENSSL_cleanse(key.data(), key.size()); }
    bool load() {
        if (geteuid() != getuid() || geteuid() == 0) return false;
        const char *home = std::getenv("HOME");
        if (!home || *home != '/') return false;
        File directory{open((std::string(home) + "/.config/openauto").c_str(),
                            O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_RDONLY)};
        if (!directory.privateFile(true) || fchdir(directory.fd) != 0) return false;
        umask(0077);
        certificate = contents("headunit.crt");
        key = contents("headunit.key");
        if (certificate.empty() || key.empty()) return false;
        const auto trust = contents("phone-ca.crt");
        if (trust.empty()) return false;
        std::unique_ptr<BIO, decltype(&BIO_free)> authority(BIO_new_mem_buf(trust.data(), trust.size()), BIO_free);
        if (!authority) return false;
        std::unique_ptr<X509, decltype(&X509_free)> anchor(PEM_read_bio_X509(authority.get(), nullptr, nullptr, nullptr), X509_free);
        if (!anchor || X509_cmp_current_time(X509_get0_notBefore(anchor.get())) >= 0 ||
            X509_cmp_current_time(X509_get0_notAfter(anchor.get())) <= 0) return false;
        using Buffer = std::unique_ptr<BIO, decltype(&BIO_free)>;
        Buffer certBio(BIO_new_mem_buf(certificate.data(), certificate.size()), BIO_free);
        Buffer keyBio(BIO_new_mem_buf(key.data(), key.size()), BIO_free);
        if (!certBio || !keyBio) return false;
        std::unique_ptr<X509, decltype(&X509_free)> cert(
            PEM_read_bio_X509(certBio.get(), nullptr, nullptr, nullptr), X509_free);
        std::unique_ptr<EVP_PKEY, decltype(&EVP_PKEY_free)> pkey(
            PEM_read_bio_PrivateKey(keyBio.get(), nullptr, [](char*, int, int, void*) { return 0; }, nullptr), EVP_PKEY_free);
        return cert && pkey && X509_cmp_current_time(X509_get0_notBefore(cert.get())) < 0
            && X509_cmp_current_time(X509_get0_notAfter(cert.get())) > 0
            && X509_check_private_key(cert.get(), pkey.get()) == 1;
    }
};
inline Identity identity;
}
