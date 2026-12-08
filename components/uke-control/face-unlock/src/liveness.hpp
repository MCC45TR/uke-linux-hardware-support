// SPDX-License-Identifier: MIT
#pragma once

#include "protocol.hpp"

#include <chrono>
#include <cmath>

namespace uke::face {

enum class Eyes { unknown, open, closed };

class Motion {
public:
    using Clock = std::chrono::steady_clock;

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
            if (!forward || (closed_ && now - *closed_ > 2s)) {
                openYaw_.reset();
                closed_.reset();
            }
            if (!forward)
                return;
            if (eyes == Eyes::closed && openYaw_ && !closed_)
                closed_ = now;
            if (eyes == Eyes::open) {
                if (closed_) {
                    ++steps_;
                    prompt_ = turn_;
                } else {
                    openYaw_ = yaw;
                }
            }
            return;
        }

        // A turn moves the nose horizontally relative to the other landmarks.
        // Compare with the same person's forward pose, independent of distance.
        const float movement = yaw - *openYaw_;
        if (prompt_ == turn_) {
            const float signedMovement = turn_ == Framing::turnLeft ? movement : -movement;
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
    Framing turn_;
    Framing prompt_ = Framing::blink;
    std::optional<float> openYaw_;
    std::optional<Clock::time_point> closed_;
    unsigned steps_{};
    bool held_{};
};

}
