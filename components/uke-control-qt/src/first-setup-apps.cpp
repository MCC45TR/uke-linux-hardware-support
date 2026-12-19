// SPDX-License-Identifier: MIT
#include "first-setup-apps.hpp"
#include "first-setup-server.hpp"
#include <sys/wait.h>
#include <cstdlib>

namespace {
bool sendState(char state) {
    return send(0, &state, 1, MSG_NOSIGNAL) == 1;
}

bool install(const std::vector<const char *> &packages) {
    if (packages.empty()) return true;
    std::vector<const char *> args{
        "/usr/bin/dnf5", "--assumeyes", "--refresh",
        "--setopt=*.gpgcheck=1", "--setopt=localpkg_gpgcheck=1", "install"
    };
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

    char message[2]{};
    if (receive(0, message, sizeof message) != 1) return 75;
    const unsigned selection = static_cast<unsigned char>(message[0]);
    if (!validApplicationSelection(selection)) return 75;

    const int lock = setupOperationLock();
    if (lock < 0) {
        sendState('B');
        return 75;
    }
    const auto repos = repositoryPackages(selection);
    if (!repos.empty() && (!sendState('R') || !install(repos))) {
        sendState('F');
        return 75;
    }
    if (!sendState('I') || !install(selectedPackages(selection))) {
        sendState('F');
        return 75;
    }
    sendState('S');
    return 0;
}
