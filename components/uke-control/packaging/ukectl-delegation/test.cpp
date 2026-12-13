// SPDX-License-Identifier: MIT
#include "delegate.hpp"
#include <cassert>
#include <cstdlib>
#include <iostream>
#include <sys/wait.h>

namespace {

void refused(const char* path, uid_t owner, char* const argv[])
{
    try {
        uke::delegate::execute(path, owner, argv);
    } catch (const std::runtime_error& error) {
        assert(std::string_view(error.what()) == "The packaged ukectl executable is unavailable");
        return;
    }
    assert(false);
}

} // namespace

int main(int argc, char** argv)
{
    assert(argc == 6);
    for (const char* command : {"wake", "charge", "cdc", "setup-cdc", "swap",
                                "actions", "microphone", "display", "update", "--self-test"})
        assert(uke::delegate::command(command));
    for (const char* command : {"", "tui", "help", "version", "unrecognized"})
        assert(!uke::delegate::command(command));

    char program[] = "uke-control";
    char handoff[] = "plymouth-handoff";
    char recovery[] = "plymouth-handoff-recover";
    char option[] = "--json";
    char alias[] = "diagnostic";
    char delimiter[] = "--";
    char path[] = "/tmp/with spaces";
    char* handoff_args[] = {program, handoff, nullptr};
    char* recovery_args[] = {program, recovery, nullptr};
    char* decorated[] = {program, handoff, option, nullptr};
    char* original[] = {program, option, alias, delimiter, path, nullptr};
    assert(uke::delegate::raw_command(2, handoff_args));
    assert(uke::delegate::raw_command(2, recovery_args));
    assert(!uke::delegate::raw_command(3, decorated));

    const uid_t owner = geteuid();
    assert(owner != 0);
    refused(argv[1], 0, original);
    refused(argv[2], owner, original);
    refused(argv[3], owner, original);
    refused(argv[4], owner, original);
    refused(argv[5], owner, original);
    refused(".", owner, original);
    refused("no-such-executable", owner, original);

    int channel[2];
    assert(pipe2(channel, O_CLOEXEC) == 0);
    const pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
        close(channel[0]);
        assert(dup2(channel[1], STDOUT_FILENO) == STDOUT_FILENO);
        close(channel[1]);
        assert(setenv("UKE_DELEGATION_TEST_CONTEXT", "original", 1) == 0);
        uke::delegate::execute(argv[1], owner, original);
    }

    close(channel[1]);
    std::string output;
    char buffer[128];
    for (ssize_t size; (size = read(channel[0], buffer, sizeof(buffer))) != 0;) {
        if (size == -1 && errno == EINTR)
            continue;
        assert(size > 0);
        output.append(buffer, static_cast<std::size_t>(size));
    }
    close(channel[0]);
    int status = 0;
    assert(waitpid(child, &status, 0) == child);
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 42);
    assert(output == "{\"rust_dispatch_probe\":true}\n");
    std::cout << "PASS: existing command routes preserve argv, environment, output and exit status\n";
}
