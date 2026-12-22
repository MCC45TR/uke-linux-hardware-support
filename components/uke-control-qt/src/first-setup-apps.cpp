// SPDX-License-Identifier: MIT
#include "first-setup-apps.hpp"
#include "first-setup-server.hpp"
#include <sys/wait.h>
#include <cstdlib>

namespace {
bool sendState(char state) {
    return send(0, &state, 1, MSG_NOSIGNAL) == 1;
}

enum class InstallMode { Refresh, Download, InstallCached };

bool install(const std::vector<const char *> &packages, InstallMode mode) {
    if (packages.empty()) return true;
    std::vector<const char *> args{
        "/usr/bin/dnf5", "--assumeyes",
        "--setopt=*.gpgcheck=1", "--setopt=localpkg_gpgcheck=1", "install"
    };
    if (mode != InstallMode::InstallCached) args.insert(args.begin() + 2, "--refresh");
    if (mode == InstallMode::Download) args.push_back("--downloadonly");
    args.insert(args.end(), packages.begin(), packages.end());
    args.push_back(nullptr);
    const pid_t child = fork();
    if (child < 0) return false;
    if (child == 0) {
        const int input = open("/dev/null", O_RDONLY | O_CLOEXEC);
        if (input < 0 || dup2(input, 0) < 0) _exit(127);
        close(input);
        if (clearenv()) _exit(127);
        setenv("PATH", "/usr/sbin:/usr/bin", 1);
        setenv("LC_ALL", "C.UTF-8", 1);
        execv(args[0], const_cast<char *const *>(args.data()));
        _exit(127);
    }
    int status = 0;
    pid_t result;
    do {
        result = waitpid(child, &status, 0);
    } while (result < 0 && errno == EINTR);
    return result == child && WIFEXITED(status) && WEXITSTATUS(status) == 0;
}
}

int main(int argc, char **) {
    using namespace first_setup;
    if (argc != 1 || geteuid() || !caller(0, appsSocketName) || !unfinished() || !localOwner(false))
        return 75;

    ApplicationRequest message{};
    if (!ready(0, 3000) ||
        recv(0, message.data(), message.size(), MSG_TRUNC) != ssize_t(message.size())) return 75;
    const auto selection = decodeApplicationSelection(message);
    if (!validApplicationSelection(selection)) return 75;

    const int lock = setupOperationLock();
    if (lock < 0) {
        sendState('B');
        return 75;
    }
    const auto repos = repositoryPackages(selection);
    if (!repos.empty() && (!sendState('R') || !install(repos, InstallMode::Refresh))) {
        sendState('F');
        return 75;
    }
    const auto packages = selectedPackages(selection);
    if (!sendState('D') || !install(packages, InstallMode::Download) ||
        !sendState('I') || !install(packages, InstallMode::InstallCached)) {
        sendState('F');
        return 75;
    }
    sendState('S');
    return 0;
}
