// SPDX-License-Identifier: MIT
#include "protocol.hpp"

#include <cstring>
#include <security/pam_ext.h>
#include <security/pam_modules.h>
#include <unistd.h>

using namespace uke::face;

extern "C" int pam_sm_authenticate(pam_handle_t *handle, int, int, const char **)
{
    const void *service = nullptr;
    if (pam_get_item(handle, PAM_SERVICE, &service) != PAM_SUCCESS || !service
        || std::strcmp(static_cast<const char *>(service), "kde-face") != 0)
        return PAM_AUTHINFO_UNAVAIL;

    const char *name = nullptr;
    if (pam_get_user(handle, &name, nullptr) != PAM_SUCCESS)
        return PAM_USER_UNKNOWN;
    const auto uid = eligibleUid(name);
    if (!uid || *uid != getuid())
        return PAM_AUTHINFO_UNAVAIL;

    const Result result = request(Operation::verify);
    if (result == Result::verified)
        return PAM_SUCCESS;
    if (result == Result::denied || result == Result::noFace) {
        pam_error(handle, "Face was not verified. Try again or use your password.");
        return PAM_AUTH_ERR;
    }
    if (result == Result::rateLimited)
        pam_error(handle, "Face unlock is temporarily paused. Use your password.");
    return PAM_AUTHINFO_UNAVAIL;
}

extern "C" int pam_sm_setcred(pam_handle_t *, int, int, const char **)
{
    return PAM_SUCCESS;
}
