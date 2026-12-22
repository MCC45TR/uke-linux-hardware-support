// SPDX-License-Identifier: MIT
#pragma once
#include <QByteArray>
#include <QString>

namespace uq {
class MotionState {
public:
    enum Action { Ignore, Release, Confirm };
    static constexpr int flatMs = 900, settleMs = 550, cooldownMs = 12000;
    static constexpr int holdMs = 120000;
    // DPMS off leaves the connected DSI panel disabled on Uke.
    static bool internalPanel(const QByteArray &status, const QByteArray &enabled, bool blanked) {
        return status == "connected" && (enabled == "enabled" || (blanked && enabled == "disabled"));
    }
    static bool reading(const QString &t) {
        return t == "vertical" || t == "tilted-up";
    }
    Action update(const QString &tilt, qint64 now) {
        if (tilt == "face-up") {
            if (flat < 0) flat = now;
            return Release;
        }
        if (!reading(tilt)) {
            flat = -1;
            return Release;
        }
        const bool lift = flat >= 0 && now - flat >= flatMs && now >= next;
        flat = -1;
        if (!lift) return Ignore;
        next = now + cooldownMs;
        return Confirm;
    }
private:
    qint64 flat = -1, next = 0;
};
}
