// SPDX-License-Identifier: MIT

#include <array>
#include <cerrno>
#include <chrono>
#include <csignal>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <fstream>
#include <optional>
#include <poll.h>
#include <string>
#include <string_view>
#include <sys/signalfd.h>
#include <sys/wait.h>
#include <unistd.h>
#include <vector>

namespace psi {

constexpr std::string_view unit_prefix = "uke-psi-background-";
constexpr std::string_view normal_budget = "max 100000";
constexpr std::string_view reduced_budget = "20000 100000";
using Clock = std::chrono::steady_clock;
constexpr auto quiet_window = std::chrono::seconds(6);

class Fd {
public:
    explicit Fd(int fd) : fd_(fd) {}
    ~Fd() { if (fd_ >= 0) close(fd_); }
    Fd(const Fd&) = delete;
    Fd& operator=(const Fd&) = delete;
    int get() const { return fd_; }
private:
    int fd_;
};

class QuietWindow {
public:
    void event(Clock::time_point now) { deadline_ = now + quiet_window; }
    void clear() { deadline_.reset(); }
    bool expired(Clock::time_point now) const { return deadline_ && now >= *deadline_; }
    int wait_ms(Clock::time_point now) const {
        if (!deadline_) return -1;
        if (expired(now)) return 0;
        return static_cast<int>(std::chrono::ceil<std::chrono::milliseconds>(*deadline_ - now).count());
    }
private:
    std::optional<Clock::time_point> deadline_;
};

std::string read_line(const std::string& path) {
    std::ifstream file(path);
    std::string line;
    std::getline(file, line);
    return line;
}

std::optional<std::string> cpu_budget_path(std::string_view membership, std::string_view unit, uid_t uid) {
    if (!unit.starts_with(unit_prefix) || !unit.ends_with(".scope")) return std::nullopt;
    const auto suffix = unit.substr(unit_prefix.size(), unit.size() - unit_prefix.size() - 6);
    if (suffix.empty() || suffix.find_first_not_of("0123456789") != suffix.npos) return std::nullopt;
    const auto account = std::to_string(uid);
    const auto group = "/user.slice/user-" + account + ".slice/user@" + account + ".service/uke.slice/"
        "uke-background.slice/" + std::string(unit);
    if (membership != "0::" + group) return std::nullopt;
    return "/sys/fs/cgroup" + group + "/cpu.max";
}

int watch_pressure(const char* path, const char* trigger) {
    const int fd = open(path, O_RDWR | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0) return -1;
    const auto bytes = std::strlen(trigger) + 1;
    if (write(fd, trigger, bytes) == static_cast<ssize_t>(bytes)) return fd;
    const auto error = errno;
    close(fd);
    errno = error;
    return -1;
}

pid_t wait_for(pid_t pid, int& status, int flags = 0) {
    pid_t waited;
    do { waited = waitpid(pid, &status, flags); } while (waited < 0 && errno == EINTR);
    return waited;
}

bool change_quota(const std::string& unit, const std::string& path, bool reduce,
                  const sigset_t& original_signals) {
    if (read_line(path) != (reduce ? normal_budget : reduced_budget)) return false;
    const pid_t request = fork();
    if (request < 0) return false;
    if (request == 0) {
        sigprocmask(SIG_SETMASK, &original_signals, nullptr);
        execl("/usr/bin/timeout", "timeout", "--kill-after=1s", "3s",
              "/usr/bin/systemctl", "--user", "--no-ask-password", "set-property", "--runtime",
              unit.c_str(), reduce ? "CPUQuota=20%" : "CPUQuota=", static_cast<char*>(nullptr));
        _exit(127);
    }
    int status = 0;
    if (wait_for(request, status) != request) return false;
    return read_line(path) == (reduce ? reduced_budget : normal_budget);
}

int monitor(const std::string& unit, char* const command[]) {
    const auto budget = cpu_budget_path(read_line("/proc/self/cgroup"), unit, getuid());
    if (!budget || read_line(*budget) != normal_budget) {
        std::fputs("An unrestricted, dedicated Uke background scope is required.\n", stderr);
        return 1;
    }
    const Fd memory(watch_pressure("/proc/pressure/memory", "some 150000 2000000"));
    const Fd io(watch_pressure("/proc/pressure/io", "some 200000 2000000"));
    if (memory.get() < 0 || io.get() < 0) {
        std::fputs("Could not subscribe to memory and I/O pressure.\n", stderr);
        return 1;
    }

    sigset_t signals, original_signals;
    sigemptyset(&signals);
    for (const int number : {SIGCHLD, SIGINT, SIGTERM, SIGHUP, SIGQUIT}) sigaddset(&signals, number);
    if (sigprocmask(SIG_BLOCK, &signals, &original_signals) < 0) return 1;
    const Fd signalled(signalfd(-1, &signals, SFD_CLOEXEC | SFD_NONBLOCK));
    if (signalled.get() < 0) return 1;

    const pid_t child = fork();
    if (child < 0) return 1;
    if (child == 0) {
        sigprocmask(SIG_SETMASK, &original_signals, nullptr);
        execvp(command[0], command);
        const int status = errno == ENOENT ? 127 : 126;
        std::perror(command[0]);
        _exit(status);
    }

    QuietWindow quiet;
    bool reduced = false;
    bool observing = true;
    int status = 0;
    std::array<pollfd, 3> watches = {{{memory.get(), POLLPRI, 0}, {io.get(), POLLPRI, 0},
                                     {signalled.get(), POLLIN, 0}}};
    pid_t waited;
    while ((waited = wait_for(child, status, WNOHANG)) == 0) {
        if (poll(watches.data(), watches.size(), quiet.wait_ms(Clock::now())) < 0) {
            if (errno == EINTR) continue;
            std::perror("poll");
            if (reduced) change_quota(unit, *budget, false, original_signals);
            sigprocmask(SIG_SETMASK, &original_signals, nullptr);
            wait_for(child, status);
            return 1;
        }
        if (watches[2].revents & POLLIN) {
            signalfd_siginfo event;
            while (read(signalled.get(), &event, sizeof(event)) == sizeof(event)) {
                if (event.ssi_signo != SIGCHLD) kill(child, static_cast<int>(event.ssi_signo));
            }
        }
        if ((waited = wait_for(child, status, WNOHANG)) != 0) break;

        const bool subscription_lost = observing &&
            ((watches[0].revents | watches[1].revents) & (POLLERR | POLLHUP | POLLNVAL));
        if (subscription_lost) {
            std::fputs("PSI subscription ended. Restoring the background budget.\n", stderr);
            observing = false;
        }
        const auto now = Clock::now();
        if (observing && ((watches[0].revents | watches[1].revents) & POLLPRI)) {
            if (!reduced) {
                reduced = change_quota(unit, *budget, true, original_signals);
                if (reduced) std::fputs("PSI pressure limited the background scope to 20% of one CPU.\n", stderr);
                else observing = false;
            }
            if (reduced) quiet.event(now);
        }
        if (reduced && (subscription_lost || quiet.expired(now))) {
            if (change_quota(unit, *budget, false, original_signals)) {
                reduced = false;
                std::fputs("Restored the background CPU budget.\n", stderr);
            } else {
                observing = false;
            }
            quiet.clear();
        }
        if (!observing && watches[0].fd != -1) {
            std::fputs("Stopped adapting this background scope.\n", stderr);
            watches[0].fd = watches[1].fd = -1;
        }
    }
    if (reduced && !change_quota(unit, *budget, false, original_signals)) {
        std::fputs("There may be a remaining limit on this transient background scope.\n", stderr);
    }
    if (waited != child) return 1;
    if (WIFEXITED(status)) return WEXITSTATUS(status);
    return WIFSIGNALED(status) ? 128 + WTERMSIG(status) : 1;
}

int launch(int argc, char** argv) {
    const auto unit = std::string(unit_prefix) + std::to_string(getpid()) + ".scope";
    std::array<char, 4096> executable;
    const auto length = readlink("/proc/self/exe", executable.data(), executable.size());
    if (length < 0 || static_cast<size_t>(length) == executable.size()) return 1;
    std::vector<std::string> arguments = {
        "/usr/bin/systemd-run", "--user", "--scope", "--quiet", "--collect", "--no-ask-password",
        "--expand-environment=no", "--slice=uke-background.slice", "--property=CPUWeight=100",
        "--unit=" + unit, "--", std::string(executable.data(), static_cast<size_t>(length)), "--inside-scope", unit, "--"
    };
    for (int index = 2; index < argc; ++index) arguments.emplace_back(argv[index]);
    std::vector<char*> exec_arguments;
    for (auto& argument : arguments) exec_arguments.push_back(argument.data());
    exec_arguments.push_back(nullptr);
    execv(exec_arguments.front(), exec_arguments.data());
    std::perror("systemd-run");
    return 1;
}

}  // namespace psi

#ifndef UKE_PSI_BACKGROUND_TEST
int main(int argc, char** argv) {
    constexpr auto usage = "Usage: uke-psi-background -- COMMAND [ARGUMENTS...]\n";
    if (argc == 2 && (std::string_view(argv[1]) == "--help" || std::string_view(argv[1]) == "-h")) {
        std::fputs(usage, stdout);
        return 0;
    }
    if (getuid() == 0 || geteuid() != getuid()) {
        std::fputs("Run this command as the user who owns the desktop session.\n", stderr);
        return 1;
    }
    if (argc >= 5 && std::string_view(argv[1]) == "--inside-scope" && std::string_view(argv[3]) == "--")
        return psi::monitor(argv[2], argv + 4);
    if (argc >= 3 && std::string_view(argv[1]) == "--") return psi::launch(argc, argv);
    std::fputs(usage, stderr);
    return 64;
}
#endif
