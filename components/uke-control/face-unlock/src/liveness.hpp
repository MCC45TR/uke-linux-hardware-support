// SPDX-License-Identifier: MIT
#pragma once

#include "protocol.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>

namespace uke::face {

enum class Eyes { unknown, open, closed };

struct Aperture {
    float left{}, right{};
};

// Per-attempt measurements only. A single verified bilateral closure can be
// shorter than two camera frames, but must be bracketed by two open eyes.
class BlinkReference {
public:
    Eyes classify(Aperture eyes) const
    {
        if (!usable(eyes.left) || !usable(eyes.right))
            return Eyes::unknown;
        if (eyes.left >= std::max(0.16F, baseline_.left * 0.74F)
            && eyes.right >= std::max(0.16F, baseline_.right * 0.74F))
            return Eyes::open;
        if (baseline_.left > 0 && eyes.left <= std::min(0.14F, baseline_.left * 0.56F)
            && eyes.right <= std::min(0.14F, baseline_.right * 0.56F))
            return Eyes::closed;
        return Eyes::unknown;
    }

    void remember(Aperture eyes)
    {
        if (classify(eyes) != Eyes::open)
            return;
        if (!baseline_.left)
            baseline_ = eyes;
        else {
            baseline_.left += (eyes.left - baseline_.left) * 0.25F;
            baseline_.right += (eyes.right - baseline_.right) * 0.25F;
        }
    }

private:
    static bool usable(float ratio) { return ratio > 0 && ratio < 0.65F; }
    Aperture baseline_{};
};

class Motion {
public:
    using Clock = std::chrono::steady_clock;

    Motion() = default;
    explicit Motion(bool left) : turn_(left ? Framing::turnLeft : Framing::turnRight) {}

    Framing prompt() const { return prompt_; }
    unsigned completed() const { return steps_; }
    bool finished() const { return steps_ == 2; }
    bool forward(float yaw) const { return openYaw_ && std::abs(yaw - *openYaw_) <= 0.10F; }

    void advance(Eyes eyes, float yaw, Clock::time_point now)
    {
        using namespace std::chrono_literals;
        if (finished())
            return;
        if (prompt_ == Framing::blink) {
            const bool forward = std::abs(yaw) <= 0.18F;
            if (!forward || (closed_ && now - closedAt_ > 2s)) {
                openYaw_.reset();
                closed_ = false;
            }
            if (!forward)
                return;
            if (eyes == Eyes::closed && openYaw_ && !closed_) {
                closedAt_ = now;
                closed_ = true;
            }
            if (eyes == Eyes::open) {
                if (closed_) {
                    if (turn_) {
                        ++steps_;
                        prompt_ = *turn_;
                    } else {
                        steps_ = 2;
                    }
                } else {
                    openYaw_ = yaw;
                }
            }
            return;
        }

        // A turn moves the nose horizontally relative to the other landmarks.
        // Compare with the same person's forward pose, independent of distance.
        const float movement = yaw - *openYaw_;
        if (prompt_ == *turn_) {
            const float signedMovement = *turn_ == Framing::turnLeft ? movement : -movement;
            const bool turned = signedMovement >= 0.20F;
            if (turned && held_) {
                held_ = false;
                prompt_ = Framing::lookForward;
                return;
            }
            held_ = turned;
        } else {
            const bool facingCamera = forward(yaw);
            if (facingCamera && held_)
                ++steps_;
            held_ = facingCamera;
        }
    }

private:
    std::optional<Framing> turn_;
    Framing prompt_ = Framing::blink;
    std::optional<float> openYaw_;
    Clock::time_point closedAt_{};
    bool closed_ = false;
    unsigned steps_{};
    bool held_{};
};

}
