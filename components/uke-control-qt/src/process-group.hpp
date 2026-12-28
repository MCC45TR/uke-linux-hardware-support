// SPDX-License-Identifier: MIT
#pragma once
#include <QProcess>
#include <csignal>
#include <sys/pidfd.h>
#include <unistd.h>

namespace uq {
// Only use with a QProcess started in its own session. A pidfd pins that
// group across a leader exit and prevents signalling a recycled numeric PID.
class ProcessGroup final {
public:
    ProcessGroup() = default;
    ProcessGroup(const ProcessGroup &) = delete;
    ProcessGroup &operator=(const ProcessGroup &) = delete;
    ~ProcessGroup() { release(); }

    void attach(const QProcess &process) {
        release();
        if (process.state() != QProcess::Running ||
            !process.unixProcessParameters().flags.testFlag(QProcess::UnixProcessFlag::CreateNewSession))
            return;
        leader = static_cast<pid_t>(process.processId());
        if (leader > 1) descriptor = ::pidfd_open(leader, 0);
    }
    void send(QProcess &process, int signal) const {
        if (leader <= 1) return;
        if (descriptor >= 0 && ::pidfd_send_signal(descriptor, signal, nullptr, PIDFD_SIGNAL_PROCESS_GROUP) == 0)
            return;
        // Older hosts can still signal the group while QProcess owns the
        // live child. Never fall back to its numeric ID after reaping.
        if (process.state() != QProcess::Running || process.processId() != leader) return;
        if (::kill(-leader, signal) == 0) return;
        if (signal == SIGTERM) process.terminate();
        else if (signal == SIGKILL) process.kill();
    }
    void release() {
        if (descriptor >= 0) ::close(descriptor);
        descriptor = -1;
        leader = 0;
    }

private:
    int descriptor = -1;
    pid_t leader = 0;
};
} // namespace uq
