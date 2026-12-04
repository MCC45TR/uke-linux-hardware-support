// SPDX-License-Identifier: MIT

#define UKE_PSI_BACKGROUND_TEST
#include "uke-psi-background.cpp"
#include <cstdlib>

void require(bool condition, const char* message) {
    if (condition) return;
    std::fprintf(stderr, "%s\n", message);
    std::exit(1);
}

int main(int argc, char** argv) {
    using namespace std::chrono;
    const auto start = psi::Clock::time_point{};
    psi::QuietWindow quiet;
    require(quiet.wait_ms(start) == -1, "Quiet monitor should wait without a timer.");
    quiet.event(start);
    require(quiet.wait_ms(start) == 6000, "Pressure should start a six-second hold.");
    quiet.event(start + seconds(4));
    require(!quiet.expired(start + seconds(6)), "Another pressure event should extend the hold.");
    require(quiet.wait_ms(start + milliseconds(9999)) == 1, "The hold must not expire early.");
    require(quiet.expired(start + seconds(10)), "Six quiet seconds should expire the hold.");
    quiet.clear();
    require(quiet.wait_ms(start + seconds(20)) == -1, "Clearing pressure should remove the timer.");

    constexpr auto membership = "0::/user.slice/user-1000.slice/user@1000.service/uke.slice/"
                                "uke-background.slice/uke-psi-background-555.scope";
    const auto expected = psi::cpu_budget_path(membership, "uke-psi-background-555.scope", 1000);
    require(expected == "/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/uke.slice/"
                        "uke-background.slice/uke-psi-background-555.scope/cpu.max",
            "The known cgroup must resolve to its own budget.");
    require(!psi::cpu_budget_path(membership, "uke-psi-background-555.scope", 1001),
            "A foreign user cannot be selected.");
    require(!psi::cpu_budget_path(membership, "uke-psi-background-556.scope", 1000),
            "A sibling scope cannot be selected.");
    require(!psi::cpu_budget_path("0::/system.slice/uke-psi-background-555.scope",
                                  "uke-psi-background-555.scope", 1000),
            "A system scope cannot be selected.");
    require(!psi::cpu_budget_path(membership, "uke-psi-background-../555.scope", 1000),
            "An invalid scope name cannot become a path.");
    require(psi::foreground_group("0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-player.scope",
                                  1000) == "/user.slice/user-1000.slice/user@1000.service/app.slice/app-player.scope",
            "The selected desktop application's scope must resolve beneath the user manager.");
    require(!psi::foreground_group(membership, 1000), "Background scopes cannot be their own pressure source.");
    require(!psi::foreground_group("0::/user.slice/user-1000.slice/user@1000.service/../peer.service", 1000),
            "A process scope cannot escape the user manager.");
    require(!psi::foreground_group("0::/user.slice/user-1001.slice/user@1001.service/app.slice/player.service", 1000),
            "Another desktop user cannot supply the pressure source.");
    require(psi::process_id("100") == 100 && !psi::process_id("100x") && !psi::process_id("0") &&
            !psi::process_id("-1") && !psi::process_id("99999999999999999999"),
            "Target PIDs must be positive and in range.");

    if (argc == 4 && std::string_view(argv[1]) == "--scope-test") {
        const auto path = psi::cpu_budget_path(psi::read_line("/proc/self/cgroup"), argv[2], getuid());
        require(path && psi::read_line(*path) == psi::normal_budget, "Start in a dedicated unrestricted test scope.");
        const psi::Fd memory(psi::watch_pressure("/proc/pressure/memory", "some 150000 2000000"));
        const psi::Fd io(psi::watch_pressure("/proc/pressure/io", "some 200000 2000000"));
        require(memory.get() >= 0 && io.get() >= 0, "The unprivileged PSI watches must register.");
        sigset_t signals;
        sigprocmask(SIG_SETMASK, nullptr, &signals);
        const std::string peer_budget = argv[3];
        require(psi::read_line(peer_budget) == psi::normal_budget, "The peer scope must start unrestricted.");
        require(psi::change_quota(argv[2], *path, true, signals), "Failed to apply the scoped budget.");
        require(psi::read_line(*path) == psi::reduced_budget, "The reduced budget must be visible in cpu.max.");
        const bool peer_unchanged = psi::read_line(peer_budget) == psi::normal_budget;
        const bool double_set = psi::change_quota(argv[2], *path, true, signals);
        const bool restored = psi::change_quota(argv[2], *path, false, signals);
        require(!double_set && restored && psi::read_line(*path) == psi::normal_budget,
                "Restore the transient quota and refuse a repeated owner change.");
        require(peer_unchanged, "Changing one scope must preserve the peer's budget.");
        std::puts("Real PSI watches registered; target cpu.max max -> 20000 -> max; peer stayed unrestricted.");
        return 0;
    }
    require(argc == 1, "Unexpected test arguments.");
    std::puts("PSI quiet-window and scope-admission checks passed.");
}
