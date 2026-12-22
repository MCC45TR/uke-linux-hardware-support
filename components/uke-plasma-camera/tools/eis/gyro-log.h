// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#include "gyro-scan.h"

#include <istream>
#include <vector>

namespace eis
{
struct GyroLog {
    double scale;
    std::vector<GyroReading> data;
    std::int64_t captureEndBoottime;
};

std::optional<GyroLog> readGyroLog(std::istream &stream);

struct CalibrationTiming {
    std::int64_t maximumGyroGapNs;
    std::int64_t stationaryWindowNs;
    double maximumEndpointRadPerSecond;
};

std::optional<Rotation> gyroRotationBetweenChartFrames(const GyroLog &log, std::int64_t firstBoottimeNs,
                                                        std::int64_t secondBoottimeNs, CalibrationTiming timing);
}
