// SPDX-License-Identifier: MIT
#pragma once

#include <cmath>
#include <optional>
#include <string>
#include <vector>

namespace uke::refresh {
struct Mode {
    std::string id;
    int width;
    int height;
    double hz;
};

inline bool validRate(double hz)
{
    for (const int qualified : {48, 50, 60, 90, 120, 144}) {
        if (std::abs(hz - qualified) < 0.08)
            return true;
    }
    return false;
}

inline const Mode *choose(const std::vector<Mode> &available, const Mode &normal,
                          std::optional<double> video, bool desktopIdle)
{
    if (video && (!std::isfinite(*video) || *video < 15 || *video > 144))
        return nullptr;
    const Mode *choice = nullptr;
    for (const auto &mode : available) {
        if (mode.width != normal.width || mode.height != normal.height
            || !validRate(mode.hz) || mode.hz > normal.hz + 0.01)
            continue;
        if (video) {
            const double multiple = std::round(mode.hz / *video);
            if (multiple < 1 || std::abs(mode.hz / multiple - *video) > 0.08)
                continue;
        } else if (!desktopIdle || std::abs(mode.hz - 60) >= 0.08) {
            continue;
        }
        if (!choice || mode.hz < choice->hz)
            choice = &mode;
    }
    return choice;
}
}
