// SPDX-License-Identifier: MIT
#pragma once

#include <cstdint>
#include <optional>
#include <sys/types.h>

namespace uke::face {

enum class Operation : std::uint32_t {
    status = 1, verify, enroll, remove, enrollGuided, enrollChallenge, verifyChallenge, enrollQuality,
    settings, requireMotion, faceOnly, enrollFaceOnly, verifyGuided,
};
enum class Result : std::uint32_t {
    off = 0, enrolled, verified, removed, denied, unavailable, busy, noFace, rateLimited, passive, motionSaved,
};

struct Request {
    std::uint32_t version = 1;
    Operation operation{};
    std::uint32_t uid{};
};

enum class Framing : std::uint32_t {
    searching, multiple, closer, center, checking, holdStill, blink, turnLeft, turnRight, lookForward, finishing,
    dark, unclear, lookStraight,
};
struct Preview {
    std::uint32_t magic = 0x554b4650; // UKFP
    std::uint32_t width{};
    std::uint32_t height{};
    Framing framing{};
    std::uint32_t accepted{};
};
constexpr std::uint32_t previewLong = 240;
constexpr std::uint32_t previewShort = 180;
constexpr std::uint32_t previewBytes = previewLong * previewShort * 3;
constexpr std::uint32_t qualityLong = 360;
constexpr std::uint32_t qualityShort = 270;
constexpr std::uint32_t qualityBytes = qualityLong * qualityShort * 2; // Native RGB565.
static_assert(sizeof(Preview) == 20);

constexpr std::uint32_t fillMagic = 0x554b464c; // UKFL, never an authentication result.
constexpr unsigned maxFillChanges = 4;
constexpr char socketPath[] = "/run/uke-face-unlock.sock";
constexpr char workerPath[] = "/usr/libexec/kscreenlocker_worker";
static_assert(sizeof(Request) == 12 && sizeof(Result) == 4);

constexpr bool qualityPreview(Operation op)
{
    return op == Operation::enrollQuality || op == Operation::enrollFaceOnly;
}

constexpr bool verification(Operation op)
{
    return op == Operation::verifyChallenge || op == Operation::verifyGuided;
}

constexpr bool placementPrompt(Framing state)
{
    return state == Framing::closer || state == Framing::multiple || state == Framing::center
        || state == Framing::dark || state == Framing::lookStraight || state == Framing::unclear;
}

using ShowPrompt = bool (*)(Framing, void *);
Result request(Operation operation, uid_t uid = 0, ShowPrompt show = nullptr, void *context = nullptr);
bool requestPending(int connection);
Result enrollPreview(uid_t uid, Operation operation);
std::optional<uid_t> eligibleUid(const char *name);
bool activeLocalSession(uid_t uid, bool requireLocked);

}
