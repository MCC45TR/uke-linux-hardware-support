// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#include "gyro-scan.h"

namespace eis
{
struct CameraPointMatch {
    Pixel reference;
    Pixel observed;
};

struct CameraRotationTrial {
    Rotation sensorRotation;
    std::span<const CameraPointMatch> matches;
};

struct CameraAxisFit {
    CameraAxes cameraAxes;
    std::array<int, 3> signedMapping;
    double maximumPixelError;
    double rmsPixelError;
};

// The rotations must cover the same times as the matched image points.
// Use intrinsics calibrated for the capture mode and static, distant points.
std::optional<CameraAxisFit> fitCameraAxes(Intrinsics camera, std::span<const CameraRotationTrial> trials,
                                           double maximumPixelError, double minimumRmsSeparation);

struct CameraOrientationTrial {
    Rotation sensorRotation;
    Rotation opticalRotation;
};

struct CameraOrientationFit {
    std::array<int, 3> signedMapping;
    double maximumRadians;
    double rmsRadians;
};

// Both rotations express the observed orientation in the reference frame.
std::optional<CameraOrientationFit> fitCameraOrientations(std::span<const CameraOrientationTrial> trials,
                                                          double maximumRadians, double minimumRmsSeparation);
}
