// SPDX-License-Identifier: MIT
// Polkit dispatch. Never accept device paths, a kernel release or a command
// from the desktop. Only the installed running kernel owns the conversion.
#include <security/pam_appl.h>
#include "first-setup-server.hpp"
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/utsname.h>
#include <pwd.h>
#include <unistd.h>
#include <cerrno>
#include <charconv>
#include <cstdlib>
#include <cstring>
#include <string>
#include <string_view>

namespace {
struct Input {
    char bytes[4097]{};
    bool used = false;
    ~Input() { explicit_bzero(bytes, sizeof bytes); }
};

int respond(int count, const pam_message **messages, pam_response **reply, void *data) {
    auto *input = static_cast<Input *>(data);
    if (input->used || count != 1 || messages[0]->msg_style != PAM_PROMPT_ECHO_OFF)
        return PAM_CONV_ERR;
    input->used = true;
    auto *r = static_cast<pam_response *>(calloc(1, sizeof(pam_response)));
    if (!r) return PAM_BUF_ERR;
    r->resp = strdup(input->bytes);
    if (!r->resp) { free(r); return PAM_BUF_ERR; }
    *reply = r;
    return PAM_SUCCESS;
}

struct SetupPolicy {
    bool conversionMode = false;
    size_t recoveryMinimum = 12;
};

bool setupReadiness(int statusFd, SetupPolicy *policy = nullptr, bool approve = false) {
    FILE *command = popen(approve ?
        "/usr/libexec/uke-control-qt/first-setup-ready --approve" :
        "/usr/libexec/uke-control-qt/first-setup-ready --status", "re");
    if (!command) return false;
    char status[2048]{};
    const size_t size = fread(status, 1, sizeof status, command);
    const bool complete = size > 0 && size < sizeof status && feof(command) && !ferror(command);
    const int result = pclose(command);
    if (complete && statusFd >= 0) {
        const ssize_t sent = send(statusFd, status, size, MSG_NOSIGNAL);
        return sent == static_cast<ssize_t>(size);
    }
    if (!complete || result != 0) {
        if (complete) std::fprintf(stderr, "First setup encryption prerequisites: %.*s",
                                  static_cast<int>(size), status);
        return false;
    }
    if (policy) {
        const std::string_view report(status, size);
        policy->conversionMode = report.starts_with("{\"minimum\":36,");
        if (policy->conversionMode && report.starts_with("{\"minimum\":36,\"recoveryMinimum\":6,"))
            policy->recoveryMinimum = 6;
    }
    return true;
}

bool confirmAccount(Input &input, const char *id) {
    uid_t uid = 0;
    if (!id) return false;
    const char *end = id + strlen(id);
    auto parsed = std::from_chars(id, end, uid);
    if (parsed.ec != std::errc{} || parsed.ptr != end || uid < 1000 || uid == 65534) return false;
    const auto *account = getpwuid(uid);
    if (!account) return false;
    pam_conv conversation{respond, &input};
    pam_handle_t *pam = nullptr;
    if (pam_start("uke-root-encryption", account->pw_name, &conversation, &pam) != PAM_SUCCESS)
        return false;
    int rc = pam_authenticate(pam, PAM_DISALLOW_NULL_AUTHTOK | PAM_SILENT);
    if (rc == PAM_SUCCESS) rc = pam_acct_mgmt(pam, PAM_SILENT);
    return pam_end(pam, rc) == PAM_SUCCESS && rc == PAM_SUCCESS && input.used;
}
}

int main(int argc, char **argv) {
    if (argc != 2 || geteuid() || isatty(0)) return 1;
    const bool setup = std::string_view(argv[1]) == "first-setup";
    if (setup && getenv("PKEXEC_UID")) return 1;
    const std::string_view action = setup ? "encrypt" : argv[1];
    if (action != "encrypt" && action != "decrypt") return 1;
    utsname system{};
    if (uname(&system) || strchr(system.release, '/')) return 1;
    const std::string tool = std::string("/usr/libexec/senemos-uke/") + system.release + "/root-setup";
    if (access(tool.c_str(), X_OK)) return 70;
    rlimit limit{};
    Input input, accountPassword;
    if (setrlimit(RLIMIT_CORE, &limit) || prctl(PR_SET_DUMPABLE, 0) ||
        mlock(&input, sizeof input)) return 1;
    size_t size = 0;
    SetupPolicy policy;
    if (setup) {
        using namespace first_setup;
        if (!authorized(0)) return 75;
        auto n = receive(0, input.bytes, sizeof input.bytes);
        if (n == static_cast<ssize_t>(sizeof readinessRequest) &&
            memcmp(input.bytes, readinessRequest, sizeof readinessRequest) == 0)
            return setupReadiness(0) ? 0 : 75;
        if (n == static_cast<ssize_t>(sizeof bootApprovalRequest) &&
            memcmp(input.bytes, bootApprovalRequest, sizeof bootApprovalRequest) == 0) {
            const int lock = setupOperationLock();
            return lock >= 0 && setupReadiness(0, nullptr, true) ? 0 : 75;
        }
        if (n < 0) return 75;
        // Keep the operation lock until enrollment finishes or root-setup takes over.
        const int lock = setupOperationLock();
        if (lock < 0 || !setupReadiness(-1, &policy)) return 75;
        if (n == static_cast<ssize_t>(sizeof separatePasswords) &&
            memcmp(input.bytes, separatePasswords, sizeof separatePasswords) == 0) {
            if (mlock(&accountPassword, sizeof accountPassword)) return 75;
            const auto accountSize = receive(0, accountPassword.bytes, sizeof accountPassword.bytes);
            if (accountSize < 1 || memchr(accountPassword.bytes, 0, accountSize)) return 75;
            n = receive(0, input.bytes, sizeof input.bytes);
        } else if (n <= 511) {
            // A client still loaded when the package was updated sends a single password.
            if (mlock(&accountPassword, sizeof accountPassword)) return 75;
            memcpy(accountPassword.bytes, input.bytes, n);
        }
        if (n < 0) return 75;
        const std::string_view recovery(input.bytes, static_cast<size_t>(n));
        if (!validRecovery(recovery, policy.recoveryMinimum, 24) || !finishEnrollment(0)) return 75;
        size = static_cast<size_t>(n);
    } else while (size < sizeof input.bytes) {
        ssize_t n = read(0, input.bytes + size, sizeof(input.bytes)-size);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) return 1;
        if (!n) break;
        size += n;
    }
    const size_t minimum = setup ? policy.recoveryMinimum : (action == "decrypt" ? 6u : 12u);
    if (size < minimum ||
        size > 4096 || memchr(input.bytes, 0, size)) return 75;
    if (action == "encrypt" &&
        !confirmAccount(setup ? accountPassword : input, setup ? "1000" : getenv("PKEXEC_UID"))) return 75;
    explicit_bzero(accountPassword.bytes, sizeof accountPassword.bytes);
    int pipefd[2];
    if (pipe(pipefd) || write(pipefd[1], input.bytes, size) != static_cast<ssize_t>(size) ||
        close(pipefd[1]) || dup2(pipefd[0], 0) < 0 || close(pipefd[0])) return 1;
    explicit_bzero(input.bytes, sizeof input.bytes);
    if (clearenv()) return 1;
    execl(tool.c_str(), tool.c_str(), policy.conversionMode ? "encrypt-first-setup" : action.data(), nullptr);
    return 1;
}
