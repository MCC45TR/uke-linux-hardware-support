// SPDX-License-Identifier: MIT
#include "recognition.hpp"
#include "vault.hpp"
#include <sys/prctl.h>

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
        && (st.st_mode & 07777) == 0600 && st.st_size == sizeof(data)
        && pread(fd, &data, sizeof(data), 0) == sizeof(data);
}

bool readRecord(int input, int vault, int directory, uid_t uid, Secrets &memory, const Account &account)
{
    auto &q = memory.request;
    q.directory = directory;
    q.uid = uid;
    if (!readExact(input, q.record) || !hasHeader(q.record, uid) || ioctl(vault, unseal, &q))
        return false;
    std::memcpy(&memory.record, q.record.data.data(), sizeof(Record));
    explicit_bzero(&q, sizeof(q));
    return validFor(memory.record, account);
}

bool writeRecord(int directory, int vault, uid_t uid, Secrets &memory, const Account &account)
{
    const auto name = std::to_string(uid);
    const auto temporary = "." + name + ".new";
    auto &q = memory.request;
    q = {directory, uid, {}};
    if (!validFor(memory.record, account))
        return false;
    std::memcpy(q.record.data.data(), &memory.record, sizeof(Record));
    if (ioctl(vault, seal, &q) || !hasHeader(q.record, uid)
        || CRYPTO_memcmp(&memory.record, q.record.data.data(), sizeof(Record)) == 0)
        return false;

    // Never write a plaintext temporary. Hold the per-UID lock until the new
    // file has been read back, authenticated, compared and atomically committed.
    if (unlinkat(directory, temporary.c_str(), 0) != 0 && errno != ENOENT)
        return false;
    const File output(openat(directory, temporary.c_str(), O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW, 0600));
    if (output.fd < 0)
        return false;
    const bool written = write(output.fd, &q.record, sizeof(q.record)) == sizeof(q.record)
        && fsync(output.fd) == 0 && readExact(output.fd, q.record) && hasHeader(q.record, uid)
        && ioctl(vault, unseal, &q) == 0 && CRYPTO_memcmp(q.record.data.data(), &memory.record, sizeof(Record)) == 0
        && localAccount(uid) == account && renameat(directory, temporary.c_str(), directory, name.c_str()) == 0;
    explicit_bzero(&q, sizeof(q));
    if (!written)
        unlinkat(directory, temporary.c_str(), 0);
    return written && fsync(directory) == 0;
}

bool privateLock(int fd)
{
    struct stat st{};
    return fstat(fd, &st) == 0 && S_ISREG(st.st_mode) && st.st_uid == 0 && st.st_nlink == 1
        && (st.st_mode & 07777) == 0600;
}

// Only a direct administrator invocation can import an old template.
// The socket, PolicyKit actions and PAM never accept plaintext records.
bool migrate(uid_t uid, int directory, int vault)
{
    if (uid < 1000 || uid == 65534 || uid == static_cast<uid_t>(-1))
        return false;
    const auto name = std::to_string(uid);
    const File runtime(open(runtimeDirectory, O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW));
    if (!safeDirectory(runtime.fd))
        return false;
    const File lock(openat(runtime.fd, name.c_str(), O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600));
    if (!privateLock(lock.fd) || flock(lock.fd, LOCK_EX | LOCK_NB))
        return false;
    const auto account = localAccount(uid);
    Locked locked;
    auto *memory = locked.get();
    if (!account || !memory)
        return false;
    const File input(openat(directory, name.c_str(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK));
    if (readRecord(input.fd, vault, directory, uid, *memory, *account))
        return true;
    return readExact(input.fd, memory->record) && validFor(memory->record, *account)
        && writeRecord(directory, vault, uid, *memory, *account);
}

Result serve(const Request &request, const ucred &peer)
{
    const bool fill = request.version == 2 && request.operation == Operation::verifyGuided;
    if ((request.version != 1 && !fill) || request.operation < Operation::status || request.operation > Operation::verifyGuided)
        return Result::denied;
    // A worker already running during the upgrade can try the old protocol.
    // Reject the obsolete operation without support for prompts.
    if (request.operation == Operation::verify)
        return Result::denied;
    const bool guided = request.operation == Operation::enrollGuided || request.operation == Operation::enrollChallenge
        || qualityPreview(request.operation);
    const bool changeMode = request.operation == Operation::requireMotion || request.operation == Operation::faceOnly;
    const bool management = changeMode || guided || request.operation == Operation::enroll || request.operation == Operation::remove;
    if (management ? peer.uid != 0 : request.uid != 0)
        return Result::denied;
    const auto uid = management ? request.uid : peer.uid;
    if (uid < 1000 || uid == 65534)
        return Result::denied;
    if (!isUke())
        return Result::unavailable;

    const File state(open(stateDirectory, O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW));
    if (!safeDirectory(state.fd))
        return Result::unavailable;

    const auto name = std::to_string(uid);
    const File runtime(open(runtimeDirectory, O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW));
    if (!safeDirectory(runtime.fd))
        return Result::unavailable;
    const File lock(openat(runtime.fd, name.c_str(), O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600));
    if (!privateLock(lock.fd))
        return Result::unavailable;
    if (flock(lock.fd, LOCK_EX | LOCK_NB) < 0)
        return errno == EWOULDBLOCK ? Result::busy : Result::unavailable;

    if (request.operation == Operation::remove) {
        if (unlinkat(state.fd, ("." + name + ".new").c_str(), 0) && errno != ENOENT)
            return Result::unavailable;
        if (unlinkat(state.fd, name.c_str(), 0) && errno != ENOENT)
            return Result::unavailable;
        return fsync(state.fd) == 0 ? Result::removed : Result::unavailable;
    }

    const bool verifying = verification(request.operation);
    if (verifying && !systemWorker(peer.pid))
        return Result::denied;
    const File vault(openVault());
    Locked locked;
    auto *memory = locked.get();
    const auto account = localAccount(uid);
    if (!account || vault.fd < 0 || !memory)
        return Result::unavailable;
    const File input(openat(state.fd, name.c_str(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK));
    auto &record = memory->record;
    const bool enrolled = (verifying || changeMode || !management)
        && readRecord(input.fd, vault.fd, state.fd, uid, *memory, *account);
    if (request.operation == Operation::status)
        return enrolled ? Result::enrolled : Result::off;

    if (request.operation == Operation::settings)
        return !enrolled ? Result::off : record.version == passiveVersion ? Result::passive : Result::enrolled;

    if (!activeLocalSession(uid, verifying) || (verifying && !enrolled))
        return Result::unavailable;

    if (changeMode) {
        if (!enrolled || !requestPending(STDIN_FILENO))
            return Result::denied;
        const bool passive = request.operation == Operation::faceOnly;
        record.version = passive ? passiveVersion : templateVersion;
        if (!writeRecord(state.fd, vault.fd, uid, *memory, *account))
            return Result::unavailable;
        return passive ? Result::passive : Result::motionSaved;
    }

    // Only the protected record selects verification policy. The PAM client
    // cannot request a weaker mode, including through legacy operations.
    const bool requireMotion = verifying ? record.version == templateVersion
                                         : request.operation != Operation::enrollFaceOnly;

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

    auto &samples = memory->samples;
    const auto result = observe(modelDirectory, samples, verifying ? &record.samples : nullptr, STDIN_FILENO, request.operation, requireMotion, fill);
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
    record.version = requireMotion ? templateVersion : passiveVersion;
    record.account = *account;
    record.samples = samples;
    return writeRecord(state.fd, vault.fd, uid, *memory, *account)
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
    const bool direct = !std::getenv("PKEXEC_UID");
    if (geteuid() == 0 && prctl(PR_SET_DUMPABLE, 0L, 0L, 0L, 0L) != 0)
        return static_cast<int>(Result::unavailable);
    if (direct && getuid() == 0 && geteuid() == 0 && isUke() &&
        ((argc == 2 && std::string_view(argv[1]) == "check-vault") ||
         (argc == 3 && std::string_view(argv[1]) == "migrate-vault"))) {
        const File state(open(stateDirectory, O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW));
        const File vault(openVault());
        if (!safeDirectory(state.fd) || vault.fd < 0 || !vaultTest(vault.fd, state.fd))
            return static_cast<int>(Result::unavailable);
        if (argc == 2)
            return 0;
        uid_t uid{};
        const auto *end = argv[2] + std::strlen(argv[2]);
        const auto parsed = std::from_chars(argv[2], end, uid);
        return parsed.ec == std::errc{} && parsed.ptr == end && migrate(uid, state.fd, vault.fd)
            ? 0 : static_cast<int>(Result::denied);
    }
    if (direct && argc == 2 && std::string_view(argv[1]) == "serve" && geteuid() == 0)
        return daemon();
    if (argc == 2 && std::string_view(argv[1]) == "status")
        return static_cast<int>(request(Operation::status));
    if (argc == 2 && std::string_view(argv[1]) == "settings")
        return static_cast<int>(request(Operation::settings));
    if (direct && argc == 3 && (std::string_view(argv[1]) == "check-models"
                                || std::string_view(argv[1]) == "benchmark")) {
        try {
            if (std::string_view(argv[1]) == "benchmark")
                benchmark(argv[2]);
            else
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
        if (uid && command == "require-motion")
            return static_cast<int>(request(Operation::requireMotion, *uid));
        if (uid && command == "face-only")
            return static_cast<int>(request(Operation::faceOnly, *uid));
        if (uid && command == "enroll-face-only")
            return static_cast<int>(enrollPreview(*uid, Operation::enrollFaceOnly));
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
