// SPDX-License-Identifier: MIT
#include "protocol.hpp"

#include <cstring>
#include <libintl.h>
#include <security/pam_ext.h>
#include <security/pam_modules.h>
#include <unistd.h>

using namespace uke::face;

namespace {

bool showInstruction(Framing prompt, void *context)
{
    const char *instruction = nullptr;
    switch (prompt) {
    case Framing::multiple: instruction = "Make sure only your face is in view."; break;
    case Framing::closer: instruction = "Move a little closer."; break;
    case Framing::dark: instruction = "Light your face from the front."; break;
    case Framing::center:
    case Framing::lookStraight: instruction = "Look straight into the camera with both eyes visible."; break;
    case Framing::unclear: instruction = "Face in view. Look straight at the camera in even light."; break;
    case Framing::blink: instruction = "1. Close both eyes briefly, then open them."; break;
    case Framing::turnLeft: instruction = "2. Turn your head a little to your left."; break;
    case Framing::turnRight: instruction = "2. Turn your head a little to your right."; break;
    case Framing::lookForward: instruction = "3. Look straight at the camera again."; break;
    default: return false;
    }
    return pam_info(static_cast<pam_handle_t *>(context), "%s", dgettext("uke-control-qt", instruction)) == PAM_SUCCESS;
}

}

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
    if (pam_info(handle, "%s", dgettext("uke-control-qt", "Look directly at the front camera.")) != PAM_SUCCESS)
        return PAM_AUTHINFO_UNAVAIL;

    const Result result = request(Operation::verifyGuided, 0, showInstruction, handle);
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
