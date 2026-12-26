// SPDX-License-Identifier: MIT
#include "protocol.hpp"

#include <array>
#include <cstdio>
#include <cerrno>
#include <csignal>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <poll.h>
#include <pwd.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <systemd/sd-login.h>
#include <systemd/sd-bus.h>
#include <unistd.h>

namespace uke::face {
namespace {
// Deliver only a bounded light level to the parent greeter. This optional
// channel is write-only from PAM and cannot answer an authentication request.
struct FillChannel {
    int fd = -1;
    explicit FillChannel(bool allowed)
    {
        if (!allowed || getuid() < 1000 || geteuid() != getuid())
            return;
        const auto parent = getppid();
        sockaddr_un addr{};
        addr.sun_family = AF_UNIX;
        std::snprintf(addr.sun_path, sizeof(addr.sun_path), "/run/user/%u/uke-fill-%d.sock", getuid(), parent);
        int stream = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
        if (stream < 0) return;
        ucred peer{};
        socklen_t length = sizeof(peer);
        if (!connect(stream, reinterpret_cast<const sockaddr *>(&addr), sizeof(addr))
            && !getsockopt(stream, SOL_SOCKET, SO_PEERCRED, &peer, &length)
            && length == sizeof(peer) && peer.uid == getuid() && peer.pid == parent && parent > 1)
            fd = stream;
        else
            close(stream);
    }
    ~FillChannel() { if (fd >= 0) close(fd); }
};
}

Result request(Operation operation, uid_t uid, ShowPrompt show, void *context)
{
    const int socket = ::socket(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0);
    if (socket < 0)
        return Result::unavailable;

    sockaddr_un address{.sun_family = AF_UNIX, .sun_path = {}};
    std::strcpy(address.sun_path, socketPath);
    ucred server{};
    socklen_t size = sizeof(server);
    const timeval timeout{.tv_sec = show ? 23 : 13, .tv_usec = 0};
    FillChannel fill(show && operation == Operation::verifyGuided);
    const Request message{.version = fill.fd >= 0 ? 2U : 1U, .operation = operation, .uid = uid};
    Result result = Result::unavailable;
    const bool ok = setsockopt(socket, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout)) == 0
        && setsockopt(socket, SOL_SOCKET, SO_SNDTIMEO, &timeout, sizeof(timeout)) == 0
        && connect(socket, reinterpret_cast<const sockaddr *>(&address), sizeof(address)) == 0
        && getsockopt(socket, SOL_SOCKET, SO_PEERCRED, &server, &size) == 0
        && size == sizeof(server) && server.uid == 0
        && send(socket, &message, sizeof(message), MSG_NOSIGNAL) == sizeof(message);
    if (ok) {
        // A guided unlock may show two placement hints and a blink prompt.
        unsigned updates = 0;
        for (auto remaining = show ? 4 : 1; remaining > 0; --remaining) {
            std::array<std::uint32_t, 2> packet{};
            const auto bytes = recv(socket, packet.data(), sizeof(packet), MSG_TRUNC);
            if (bytes == sizeof(Result)) {
                if (packet[0] <= static_cast<std::uint32_t>(Result::motionSaved))
                    result = static_cast<Result>(packet[0]);
                break;
            }
            if (bytes == sizeof(packet) && packet[0] == fillMagic) {
                if (fill.fd < 0 || packet[1] > 2 || ++updates > maxFillChanges) break;
                const unsigned char level = packet[1];
                send(fill.fd, &level, 1, MSG_DONTWAIT | MSG_NOSIGNAL);
                ++remaining; // independent of the existing PAM hint budget
                continue;
            }
            const auto prompt = static_cast<Framing>(packet[1]);
            const bool allowed = (prompt >= Framing::blink && prompt <= Framing::lookForward)
                || (operation == Operation::verifyGuided && placementPrompt(prompt));
            if (!show || bytes != sizeof(packet) || packet[0] != Preview{}.magic
                || !allowed || !show(prompt, context))
                break;
        }
    }
    close(socket);
    return result;
}

Result enrollPreview(uid_t uid, Operation operation)
{
    const int socket = ::socket(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0);
    if (socket < 0)
        return Result::unavailable;

    sockaddr_un address{.sun_family = AF_UNIX, .sun_path = {}};
    std::strcpy(address.sun_path, socketPath);
    ucred server{};
    socklen_t size = sizeof(server);
    const Request message{.operation = operation, .uid = uid};
    Result result = Result::unavailable;
    if (connect(socket, reinterpret_cast<const sockaddr *>(&address), sizeof(address)) == 0
        && getsockopt(socket, SOL_SOCKET, SO_PEERCRED, &server, &size) == 0
        && size == sizeof(server) && server.uid == 0
        && send(socket, &message, sizeof(message), MSG_NOSIGNAL) == sizeof(message)) {
        std::signal(SIGPIPE, SIG_IGN);
        std::array<char, sizeof(Preview) + qualityBytes> packet;
        const auto packetBytes = sizeof(Preview) + (qualityPreview(operation) ? qualityBytes : previewBytes);
        pollfd fds[]{ {socket, POLLIN, 0}, {STDIN_FILENO, POLLIN, 0} };
        while (poll(fds, std::size(fds), 37000) > 0 && fds[1].revents == 0) {
            const auto count = recv(socket, packet.data(), packet.size(), MSG_TRUNC);
            if (count == static_cast<ssize_t>(sizeof(Result))) {
                std::memcpy(&result, packet.data(), sizeof(result));
                if (result > Result::rateLimited)
                    result = Result::unavailable;
                break;
            }
            if (count != static_cast<ssize_t>(packetBytes))
                break;
            std::size_t sent = 0;
            while (sent < packetBytes) {
                const auto bytes = write(STDOUT_FILENO, packet.data() + sent, packetBytes - sent);
                if (bytes < 0 && errno == EINTR)
                    continue;
                if (bytes <= 0)
                    break;
                sent += bytes;
            }
            if (sent != packetBytes)
                break;
        }
    }
    close(socket);
    return result;
}

bool requestPending(int connection)
{
    pollfd peer{.fd = connection, .events = POLLRDHUP, .revents = 0};
    return poll(&peer, 1, 0) == 0;
}

std::optional<uid_t> eligibleUid(const char *name)
{
    passwd account{}, *found = nullptr;
    char storage[16384];
    if (!name || getpwnam_r(name, &account, storage, sizeof(storage), &found) != 0
        || !found || account.pw_uid < 1000 || account.pw_uid == 65534)
        return {};
    return account.pw_uid;
}

bool activeLocalSession(uid_t uid, bool requireLocked)
{
    char *rawSession = nullptr;
    if (sd_uid_get_display(uid, &rawSession) < 0)
        return false;
    const std::unique_ptr<char, decltype(&free)> session(rawSession, free);
    if (sd_session_is_active(session.get()) != 1 || sd_session_is_remote(session.get()) != 0)
        return false;
    char *rawSeat = nullptr;
    if (sd_session_get_seat(session.get(), &rawSeat) < 0)
        return false;
    const std::unique_ptr<char, decltype(&free)> seat(rawSeat, free);
    if (std::strcmp(seat.get(), "seat0") != 0)
        return false;
    // Read the lock state from logind rather than the caller's environment.
    sd_bus *rawBus = nullptr;
    if (sd_bus_open_system(&rawBus) < 0)
        return false;
    const std::unique_ptr<sd_bus, decltype(&sd_bus_unref)> bus(rawBus, sd_bus_unref);
    sd_bus_message *rawReply = nullptr;
    if (sd_bus_call_method(bus.get(), "org.freedesktop.login1", "/org/freedesktop/login1",
                           "org.freedesktop.login1.Manager", "GetSession", nullptr, &rawReply, "s", session.get()) < 0)
        return false;
    const std::unique_ptr<sd_bus_message, decltype(&sd_bus_message_unref)> reply(rawReply, sd_bus_message_unref);
    const char *path = nullptr;
    int locked = 0;
    return sd_bus_message_read(reply.get(), "o", &path) > 0
        && sd_bus_get_property_trivial(bus.get(), "org.freedesktop.login1", path,
                                       "org.freedesktop.login1.Session", "LockedHint", nullptr, 'b', &locked) >= 0
        && (locked != 0) == requireLocked;
}

}
