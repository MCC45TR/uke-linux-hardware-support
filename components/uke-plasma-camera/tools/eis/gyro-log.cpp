// SPDX-License-Identifier: GPL-2.0-or-later
#include "gyro-log.h"

#include <algorithm>
#include <charconv>
#include <cmath>
#include <limits>
#include <string>

namespace eis
{
namespace
{
template<class Value>
bool number(std::string_view text, Value &value)
{
    const auto result = std::from_chars(text.data(), text.data() + text.size(), value);
    return result.ec == std::errc{} && result.ptr == text.data() + text.size();
}

std::optional<std::array<std::byte, 32>> recordFromHex(std::string_view text)
{
    std::array<std::byte, 32> record{};
    if (text.size() != record.size() * 2) {
        return {};
    }
    for (std::size_t i = 0; i < record.size(); ++i) {
        unsigned int value{};
        const auto pair = text.substr(i * 2, 2);
        const auto result = std::from_chars(pair.data(), pair.data() + pair.size(), value, 16);
        if (result.ec != std::errc{} || result.ptr != pair.data() + pair.size()) {
            return {};
        }
        record[i] = static_cast<std::byte>(value);
    }
    return record;
}

bool stationary(std::span<const GyroReading> readings, std::int64_t time, CalibrationTiming timing)
{
    const auto window = timing.stationaryWindowNs;
    if (time < window || time > std::numeric_limits<std::int64_t>::max() - window) {
        return false;
    }
    const auto lower = time - window;
    const auto upper = time + window;
    const auto &first = readings.front();
    const auto &last = readings.back();
    if (lower < first.boottimeNs || upper > last.boottimeNs) {
        return false;
    }
    const auto timestamp = [](const GyroReading &reading, std::int64_t t) { return reading.boottimeNs < t; };
    auto current = std::lower_bound(readings.begin(), readings.end(), lower, timestamp);
    if (current->boottimeNs > lower) {
        --current;
    }
    const auto end = std::lower_bound(readings.begin(), readings.end(), upper, timestamp);
    for (; current != end + 1; ++current) {
        const auto &rate = current->sensorRadiansPerSecond;
        if (!(std::hypot(rate.x, rate.y, rate.z) <= timing.maximumEndpointRadPerSecond)
            || (current != end && (current + 1)->boottimeNs - current->boottimeNs > timing.maximumGyroGapNs)) {
            return false;
        }
    }
    return true;
}
}

std::optional<GyroLog> readGyroLog(std::istream &stream)
{
    constexpr std::string_view header = "layout=le:s64/64:xyz+timestamp scale=";
    constexpr std::string_view clock = " clock=boottime acquisition=1";
    constexpr std::string_view end = "capture_end_boottime_ns=";
    GyroLog log{};
    std::string line;
    bool restored = false;
    while (std::getline(stream, line)) {
        if (!line.empty() && line.back() == '\r') {
            line.pop_back();
        }
        const std::string_view text(line);
        if (text.starts_with(header) && text.ends_with(clock)) {
            const auto scale = text.substr(header.size(), text.size() - header.size() - clock.size());
            if (log.scale != 0 || !number(scale, log.scale) || !std::isfinite(log.scale) || log.scale <= 0) {
                return {};
            }
        } else if (text.starts_with("scan=")) {
            const auto record = recordFromHex(text.substr(5));
            if (!record || log.captureEndBoottime || restored) {
                return {};
            }
            const auto previous = log.data.empty() ? 0 : log.data.back().boottimeNs;
            auto reading = decodeGyroScan(*record, log.scale, previous);
            if (!reading) {
                return {};
            }
            log.data.push_back(*reading);
        } else if (text.starts_with(end)) {
            if (log.captureEndBoottime || log.data.empty() || !number(text.substr(end.size()), log.captureEndBoottime)
                || log.captureEndBoottime < log.data.back().boottimeNs) {
                return {};
            }
        } else if (text == "restored=1") {
            if (!log.captureEndBoottime || restored) {
                return {};
            }
            restored = true;
        } else if (!text.starts_with("mount_matrix=")) {
            return {};
        }
    }
    if (!stream.eof() || !restored || log.captureEndBoottime <= 0 || log.data.size() < 2) {
        return {};
    }
    return log;
}

std::optional<Rotation> gyroRotationBetweenChartFrames(const GyroLog &log, std::int64_t first,
                                                        std::int64_t second, CalibrationTiming timing)
{
    if (log.data.size() < 2 || timing.maximumGyroGapNs <= 0 || timing.stationaryWindowNs <= 0
        || !std::isfinite(timing.maximumEndpointRadPerSecond) || timing.maximumEndpointRadPerSecond <= 0
        || first >= second || !stationary(log.data, first, timing) || !stationary(log.data, second, timing)) {
        return {};
    }
    std::vector<GyroSample> samples;
    samples.reserve(log.data.size());
    for (const auto &reading : log.data) {
        samples.push_back({reading.boottimeNs, reading.sensorRadiansPerSecond});
    }
    return integrate(samples, first, second, timing.maximumGyroGapNs);
}
}
