// SPDX-License-Identifier: GPL-2.0-or-later
#include "camera-axis-calibration.h"

#include <algorithm>
#include <cmath>
#include <limits>
#include <utility>

namespace eis
{
namespace
{
const double inadmissible = std::numeric_limits<double>::infinity();

bool unitRotation(Rotation rotation)
{
    return std::abs(std::hypot(rotation.w, std::hypot(rotation.x, rotation.y, rotation.z)) - 1) <= 1e-6;
}

template<class Trial>
bool hasIndependentRotations(std::span<const Trial> trials)
{
    // Below one degree, optical localization noise can dominate an axis fit.
    constexpr double minimumVectorLength = 0.0087265355;
    std::optional<std::array<double, 3>> first;
    bool independent = false;
    for (const auto &trial : trials) {
        const auto &[w, x, y, z] = trial.sensorRotation;
        const double vectorLength = std::hypot(x, y, z);
        if (!unitRotation(trial.sensorRotation)) {
            return false;
        }
        if (vectorLength < minimumVectorLength) {
            continue;
        }
        const std::array<double, 3> axis{x / vectorLength, y / vectorLength, z / vectorLength};
        if (!first) {
            first = axis;
            continue;
        }
        const double dot = axis[0] * (*first)[0] + axis[1] * (*first)[1] + axis[2] * (*first)[2];
        independent |= std::abs(dot) <= 0.8660254038; // At least 30 degrees between rotation axes.
    }
    return independent;
}

struct Error {
    double maximum;
    double rms;
};

template<class Evaluate>
std::optional<std::pair<std::array<int, 3>, Error>> chooseMapping(Evaluate evaluate, double maximumError,
                                                                 double minimumRmsSeparation)
{
    if (!std::isfinite(maximumError) || maximumError <= 0 || !std::isfinite(minimumRmsSeparation)
        || minimumRmsSeparation <= 0) {
        return {};
    }
    std::array<int, 3> order{1, 2, 3};
    std::optional<std::pair<std::array<int, 3>, Error>> best;
    double runnerUp = inadmissible;
    do {
        for (unsigned int mask = 0; mask < 8; ++mask) {
            auto axes = order;
            for (std::size_t axis = 0; axis < axes.size(); ++axis) {
                if (mask & (1U << axis)) {
                    axes[axis] = -axes[axis];
                }
            }
            const auto mapping = CameraAxes::fromSignedAxes(axes);
            if (!mapping) {
                continue;
            }
            const auto error = evaluate(*mapping);
            if (!std::isfinite(error.rms)) {
                continue;
            }
            if (!best || error.rms < best->second.rms) {
                runnerUp = best ? best->second.rms : inadmissible;
                best = std::pair{axes, error};
            } else {
                runnerUp = std::min(runnerUp, error.rms);
            }
        }
    } while (std::next_permutation(order.begin(), order.end()));
    if (!best || best->second.maximum > maximumError || runnerUp - best->second.rms < minimumRmsSeparation) {
        return {};
    }
    return best;
}

Error reprojectionError(CameraAxes mapping, Intrinsics camera, std::span<const CameraRotationTrial> trials)
{
    double maximum = 0;
    double squared = 0;
    std::size_t count = 0;
    for (const auto &trial : trials) {
        const auto cameraRotation = mapping.align(trial.sensorRotation);
        for (const auto &match : trial.matches) {
            const auto predicted = sourcePixel(cameraRotation, camera, match.reference);
            if (!predicted) {
                return {inadmissible, inadmissible};
            }
            const double distance = std::hypot(predicted->x - match.observed.x, predicted->y - match.observed.y);
            if (!std::isfinite(distance)) {
                return {inadmissible, inadmissible};
            }
            maximum = std::max(maximum, distance);
            squared += distance * distance;
            ++count;
        }
    }
    return {maximum, std::sqrt(squared / static_cast<double>(count))};
}

Error orientationError(CameraAxes mapping, std::span<const CameraOrientationTrial> trials)
{
    double maximum = 0;
    double squared = 0;
    for (const auto &trial : trials) {
        const auto sensor = mapping.align(trial.sensorRotation);
        const auto optical = trial.opticalRotation;
        const double minus = std::hypot(sensor.w - optical.w,
            std::hypot(sensor.x - optical.x, sensor.y - optical.y, sensor.z - optical.z));
        const double plus = std::hypot(sensor.w + optical.w,
            std::hypot(sensor.x + optical.x, sensor.y + optical.y, sensor.z + optical.z));
        const double angle = 4 * std::asin(std::min({minus / 2, plus / 2, 1.0}));
        maximum = std::max(maximum, angle);
        squared += angle * angle;
    }
    return {maximum, std::sqrt(squared / static_cast<double>(trials.size()))};
}
}

std::optional<CameraAxisFit> fitCameraAxes(Intrinsics camera, std::span<const CameraRotationTrial> trials,
                                          double maximumPixelError, double minimumRmsSeparation)
{
    if (!hasIndependentRotations(trials)
        || std::any_of(trials.begin(), trials.end(), [](const auto &trial) { return trial.matches.size() < 3; })) {
        return {};
    }
    const auto best = chooseMapping([&](CameraAxes axes) { return reprojectionError(axes, camera, trials); },
                                    maximumPixelError, minimumRmsSeparation);
    if (!best) {
        return {};
    }
    const auto &[axes, error] = *best;
    return CameraAxisFit{*CameraAxes::fromSignedAxes(axes), axes, error.maximum, error.rms};
}

std::optional<CameraOrientationFit> fitCameraOrientations(std::span<const CameraOrientationTrial> trials,
                                                          double maximumRadians, double minimumRmsSeparation)
{
    if (!hasIndependentRotations(trials)
        || std::any_of(trials.begin(), trials.end(), [](const auto &trial) { return !unitRotation(trial.opticalRotation); })) {
        return {};
    }
    const auto best = chooseMapping([&](CameraAxes axes) { return orientationError(axes, trials); },
                                    maximumRadians, minimumRmsSeparation);
    if (!best) {
        return {};
    }
    const auto &[axes, error] = *best;
    return CameraOrientationFit{axes, error.maximum, error.rms};
}
}
