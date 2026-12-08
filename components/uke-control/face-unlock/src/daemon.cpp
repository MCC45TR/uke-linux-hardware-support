// SPDX-License-Identifier: MIT
#include "recognition.hpp"

#include <openssl/sha.h>
#include <shadow.h>

#include <charconv>
#include <cerrno>
#include <cstdio>
#include <cstring>
#include <ctime>
#include <fcntl.h>
#include <memory>
#include <pwd.h>
#include <stdexcept>
#include <string>
#include <string_view>
#include <sys/file.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

namespace uke::face {
namespace {

constexpr char modelDirectory[] = "/usr/share/uke-control/face-unlock";
constexpr char stateDirectory[] = "/var/lib/uke-face-unlock";
constexpr char runtimeDirectory[] = "/run/uke-face-unlock";
constexpr std::array<char, 8> templateVersion{'U', 'K', 'E', 'F', 'A', 'C', 'E', '1'};

using Account = std::array<unsigned char, SHA256_DIGEST_LENGTH>;
struct Record {
    std::array<char, 8> version = templateVersion;
    Account account{};
    Template samples{};
};
struct Rate {
    std::int64_t last{};
    unsigned int failures{};
};

struct File {
    explicit File(int fd) : fd(fd) {}
    ~File() { if (fd >= 0) close(fd); }
    File(const File &) = delete;
    File &operator=(const File &) = delete;
    const int fd;
};

std::optional<Account> localAccount(uid_t uid)
{
    if (uid < 1000 || uid == 65534)
        return {};
    passwd entry{}, *user = nullptr;
    char userBuffer[16384];
    if (getpwuid_r(uid, &entry, userBuffer, sizeof(userBuffer), &user) != 0 || !user)
        return {};
    // Bind the enrollment to the local password credential and expire it when
    // the password is reset or the local account is locked.
    const auto closeShadow = [](FILE *file) { fclose(file); };
    std::unique_ptr<FILE, decltype(closeShadow)> shadow(fopen("/etc/shadow", "re"), closeShadow);
    if (!shadow)
        return {};
    spwd credential{}, *found = nullptr;
    char shadowBuffer[16384]{};
    struct Erase {
        char *data;
        ~Erase() { explicit_bzero(data, 16384); }
    } erase{shadowBuffer};
    while (fgetspent_r(shadow.get(), &credential, shadowBuffer, sizeof(shadowBuffer), &found) == 0 && found) {
        if (std::strcmp(entry.pw_name, credential.sp_namp) != 0)
            continue;
        const auto now = std::time(nullptr) / 86400;
        if (now <= 0 || credential.sp_pwdp[0] != '$' || credential.sp_lstchg <= 0
            || (credential.sp_expire >= 0 && now >= credential.sp_expire)
            || (credential.sp_max >= 0 && now - credential.sp_lstchg >= credential.sp_max))
            return {};
        Account fingerprint{};
        SHA256(reinterpret_cast<const unsigned char *>(credential.sp_pwdp),
               std::strlen(credential.sp_pwdp), fingerprint.data());
        return fingerprint;
    }
    return {};
}

bool isUke()
{
    const File compatible(open("/sys/firmware/devicetree/base/compatible", O_RDONLY | O_CLOEXEC));
    char values[256]{};
    const auto length = read(compatible.fd, values, sizeof(values));
    constexpr char board[] = "xiaomi,uke";
    return length >= static_cast<ssize_t>(sizeof(board)) && std::memcmp(values, board, sizeof(board)) == 0;
}

bool systemWorker(pid_t pid)
{
    struct stat worker{}, executable{};
    const auto path = "/proc/" + std::to_string(pid) + "/exe";
    return stat(workerPath, &worker) == 0 && S_ISREG(worker.st_mode) && worker.st_uid == 0
        && !(worker.st_mode & 0022) && stat(path.c_str(), &executable) == 0
        && worker.st_dev == executable.st_dev && worker.st_ino == executable.st_ino;
}

template<class T>
bool readExact(int fd, T &data)
{
    struct stat st{};
    return fstat(fd, &st) == 0 && S_ISREG(st.st_mode) && st.st_uid == 0 && st.st_nlink == 1
        && (st.st_mode & 0777) == 0600 && st.st_size == sizeof(data)
        && pread(fd, &data, sizeof(data), 0) == sizeof(data);
}

bool writeRecord(int directory, const std::string &name, const Record &record)
{
    const auto temporary = "." + name + ".new";
    // Requests for this UID hold the same lock. A terminated capture can
    // therefore leave a temporary file for the next enrollment to reclaim.
    if (unlinkat(directory, temporary.c_str(), 0) != 0 && errno != ENOENT)
        return false;
    const File output(openat(directory, temporary.c_str(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW, 0600));
    const bool written = output.fd >= 0 && write(output.fd, &record, sizeof(record)) == sizeof(record)
        && fsync(output.fd) == 0 && renameat(directory, temporary.c_str(), directory, name.c_str()) == 0;
    if (!written)
        unlinkat(directory, temporary.c_str(), 0);
    return written && fsync(directory) == 0;
}

Result serve(const Request &request, const ucred &peer)
{
    if (request.version != 1 || request.operation < Operation::status || request.operation > Operation::enrollQuality)
        return Result::denied;
    // A worker already running during the upgrade can try the old protocol.
    // Only the current verification operation supports motion prompts.
    if (request.operation == Operation::verify)
        return Result::denied;
    const bool guided = request.operation == Operation::enrollGuided || request.operation == Operation::enrollChallenge
        || request.operation == Operation::enrollQuality;
    const bool management = guided || request.operation == Operation::enroll || request.operation == Operation::remove;
    if (management ? peer.uid != 0 : request.uid != 0)
        return Result::denied;
    const auto uid = management ? request.uid : peer.uid;
    if (uid < 1000 || uid == 65534)
        return Result::denied;
    if (!isUke())
        return Result::unavailable;

    const File state(open(stateDirectory, O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW));
    if (state.fd < 0)
        return Result::unavailable;

    const auto name = std::to_string(uid);
    const auto lockName = std::string(runtimeDirectory) + "/" + name;
    const File lock(open(lockName.c_str(), O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600));
    if (lock.fd < 0)
        return Result::unavailable;
    if (flock(lock.fd, LOCK_EX | LOCK_NB) < 0)
        return errno == EWOULDBLOCK ? Result::busy : Result::unavailable;

    if (request.operation == Operation::remove) {
        if (unlinkat(state.fd, name.c_str(), 0) == 0)
            return fsync(state.fd) == 0 ? Result::removed : Result::unavailable;
        return errno == ENOENT ? Result::removed : Result::unavailable;
    }

    const auto account = localAccount(uid);
    if (!account)
        return Result::unavailable;
    const File input(openat(state.fd, name.c_str(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK));
    Record record;
    const bool enrolled = readExact(input.fd, record) && record.version == templateVersion
        && record.account == *account && valid(record.samples);
    if (request.operation == Operation::status)
        return enrolled ? Result::enrolled : Result::off;

    const bool verifying = request.operation == Operation::verifyChallenge;
    if (!activeLocalSession(uid, verifying) || (verifying && (!enrolled || !systemWorker(peer.pid))))
        return Result::unavailable;

    // Charge the attempt before camera access, so killing or cancelling the
    // worker cannot reset the retry limit. The next attempt after cooldown
    // gets a fresh budget. The password path has its own PAM policy.
    Rate rate{};
    readExact(lock.fd, rate);
    timespec clock{};
    if (clock_gettime(CLOCK_BOOTTIME, &clock) != 0)
        return Result::unavailable;
    constexpr auto cooldown = 30;
    if (clock.tv_sec - rate.last >= cooldown)
        rate.failures = 0;
    if (verifying && rate.failures >= 5)
        return Result::rateLimited;
    if (verifying) {
        rate.last = clock.tv_sec;
        ++rate.failures;
        if (pwrite(lock.fd, &rate, sizeof(rate), 0) != sizeof(rate))
            return Result::unavailable;
    }

    Template samples{};
    const auto result = observe(modelDirectory, samples, verifying ? &record.samples : nullptr, STDIN_FILENO, request.operation);
    if (result != Result::verified && result != Result::enrolled)
        return result;
    if (!requestPending(STDIN_FILENO) || !activeLocalSession(uid, verifying) || localAccount(uid) != account)
        return Result::denied;
    if (verifying) {
        rate.failures = 0;
        if (pwrite(lock.fd, &rate, sizeof(rate), 0) != sizeof(rate))
            return Result::unavailable;
        return Result::verified;
    }
    return valid(samples) && writeRecord(state.fd, name, Record{templateVersion, *account, samples})
        ? Result::enrolled : Result::unavailable;
}

int daemon()
{
    ucred peer{};
    socklen_t size = sizeof(peer);
    const timeval timeout{.tv_sec = 1, .tv_usec = 0};
    Request message{};
    auto result = Result::unavailable;
    if (setsockopt(STDIN_FILENO, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout)) == 0
        && getsockopt(STDIN_FILENO, SOL_SOCKET, SO_PEERCRED, &peer, &size) == 0
        && size == sizeof(peer) && recv(STDIN_FILENO, &message, sizeof(message), MSG_TRUNC) == sizeof(message)) {
        try {
            result = serve(message, peer);
        } catch (const std::exception &) {
            // Vision and camera failures must leave the password path available.
        }
    }
    send(STDIN_FILENO, &result, sizeof(result), MSG_NOSIGNAL);
    return 0;
}

std::optional<uid_t> caller()
{
    const char *value = std::getenv("PKEXEC_UID");
    if (!value || getuid() != 0 || geteuid() != 0)
        return {};
    uid_t uid{};
    const auto *end = value + std::strlen(value);
    const auto result = std::from_chars(value, end, uid);
    if (result.ec != std::errc{} || result.ptr != end || uid < 1000 || uid == 65534)
        return {};
    return uid;
}

}
}

int main(int argc, char **argv)
{
    using namespace uke::face;
    umask(0077);
    if (argc == 2 && std::string_view(argv[1]) == "serve" && geteuid() == 0)
        return daemon();
    if (argc == 2 && std::string_view(argv[1]) == "status")
        return static_cast<int>(request(Operation::status));
    if (argc == 3 && std::string_view(argv[1]) == "check-models") {
        try {
            checkModels(argv[2]);
            return 0;
        } catch (const std::exception &error) {
            std::fprintf(stderr, "%s\n", error.what());
            return 1;
        }
    }
    if (argc == 2) {
        const std::string_view command(argv[1]);
        const auto uid = caller();
        if (uid && command == "enroll-guided")
            return static_cast<int>(enrollPreview(*uid, Operation::enrollGuided));
        if (uid && command == "enroll-challenge")
            return static_cast<int>(enrollPreview(*uid, Operation::enrollChallenge));
        if (uid && command == "enroll-quality")
            return static_cast<int>(enrollPreview(*uid, Operation::enrollQuality));
        if (uid && (command == "enroll" || command == "remove"))
            return static_cast<int>(request(command == "enroll" ? Operation::enroll : Operation::remove, *uid));
    }
    return static_cast<int>(Result::denied);
}
