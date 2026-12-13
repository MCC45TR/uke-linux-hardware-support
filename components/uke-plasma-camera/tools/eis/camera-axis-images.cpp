// SPDX-License-Identifier: GPL-2.0-or-later
#include "camera-axis-calibration.h"
#include "checkerboard.h"
#include "gyro-log.h"
#include "exposure-delay.h"
#include "plasmacamera/documentprocessing.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>

#include <opencv2/calib3d.hpp>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <fstream>
#include <limits>
#include <vector>

namespace
{
using Matches = std::array<eis::CameraPointMatch, 4>;

struct LensCorrection {
    QSize size;
    cv::Matx33d camera;
    cv::Vec<double, 5> distortion;
};

struct Checkerboard {
    cv::Size size;
    std::vector<cv::Point3f> points;
    double maximumPoseRmsPixels;
    double minimumPoseRmsSeparation;
    double maximumRotationErrorRadians;
    double minimumRotationRmsSeparation;
};

double number(QJsonValue value)
{
    return value.toDouble(std::numeric_limits<double>::quiet_NaN());
}

std::int64_t nanoseconds(QJsonValue value)
{
    bool ok = false;
    const auto result = value.toString().toLongLong(&ok);
    return ok ? result : -1;
}

std::optional<eis::GyroLog> loadGyro(const QDir &directory, const QString &path)
{
    if (path.isEmpty()) {
        return {};
    }
    std::ifstream observations(QFile::encodeName(directory.filePath(path)).constData());
    return eis::readGyroLog(observations);
}

std::vector<cv::Point2d> chartPixels(const QPolygonF &corners, QSize size, const std::optional<LensCorrection> &lens)
{
    std::vector<cv::Point2d> raw;
    for (const auto &point : corners) {
        raw.emplace_back(point.x() * (size.width() - 1), point.y() * (size.height() - 1));
    }
    if (!lens) {
        return raw;
    }
    std::vector<cv::Point2d> corrected;
    cv::undistortPoints(raw, corrected, lens->camera, lens->distortion, cv::noArray(), lens->camera);
    return corrected;
}

std::optional<Matches> matchChart(const QImage &reference, const QImage &observed,
                                  const std::optional<LensCorrection> &lens)
{
    if (reference.isNull() || observed.isNull() || reference.size() != observed.size()
        || (lens && lens->size != reference.size())) {
        return {};
    }
    const QPolygonF corners = findDocumentCorners(reference);
    const QPolygonF tracked = findDocumentCorners(observed);
    const QPolygonF fallback = defaultDocumentCorners();
    if (corners.size() != 4 || tracked.size() != 4 || corners == fallback || tracked == fallback) {
        return {};
    }
    const auto first = chartPixels(corners, reference.size(), lens);
    const auto second = chartPixels(tracked, observed.size(), lens);
    Matches matched{};
    for (std::size_t i = 0; i < matched.size(); ++i) {
        matched[i] = {{first[i].x, first[i].y}, {second[i].x, second[i].y}};
    }
    return matched;
}

std::optional<cv::Matx33d> checkerboardOrientation(const QImage &image, const Checkerboard &board,
                                                    const LensCorrection &lens)
{
    if (image.size() != lens.size) {
        return {};
    }
    const auto corners = eis::checkerboardCorners(image, board.size);
    if (!corners) {
        return {};
    }
    std::vector<cv::Vec3d> rotations, translations;
    std::vector<double> errors;
    if (cv::solvePnPGeneric(board.points, *corners, lens.camera, lens.distortion, rotations, translations,
                           false, cv::SOLVEPNP_IPPE, cv::noArray(), cv::noArray(), errors) != 2
        || errors.size() != 2 || !std::isfinite(errors[0]) || !std::isfinite(errors[1])) {
        return {};
    }
    const std::size_t best = errors[0] <= errors[1] ? 0 : 1;
    // OpenCV reports RMS per coordinate. Compare Euclidean pixel error.
    if (std::abs(errors[0] - errors[1]) * std::sqrt(2.0) < board.minimumPoseRmsSeparation) {
        return {};
    }
    auto rotation = rotations[best];
    auto translation = translations[best];
    cv::solvePnPRefineLM(board.points, *corners, lens.camera, lens.distortion, rotation, translation);
    std::vector<cv::Point2f> projected;
    cv::projectPoints(board.points, rotation, translation, lens.camera, lens.distortion, projected);
    const double rms = cv::norm(*corners, projected, cv::NORM_L2) / std::sqrt(static_cast<double>(board.points.size()));
    cv::Matx33d matrix;
    cv::Rodrigues(rotation, matrix);
    const auto visible = [&](const cv::Point3f &point) {
        return matrix(2, 0) * point.x + matrix(2, 1) * point.y + translation[2] > 0;
    };
    if (!(rms <= board.maximumPoseRmsPixels) || !cv::checkRange(matrix)
        || !cv::checkRange(translation) || !std::all_of(board.points.begin(), board.points.end(), visible)) {
        return {};
    }
    return matrix;
}

eis::Rotation relativeRotation(const cv::Matx33d &reference, const cv::Matx33d &observed)
{
    // Each pose maps board coordinates into the camera. Map the observed
    // camera into the reference camera for the gyro convention.
    cv::Vec3d axis;
    cv::Rodrigues(reference * observed.t(), axis);
    const double angle = cv::norm(axis);
    const double factor = angle > 0 ? std::sin(angle / 2) / angle : 0.5;
    return {std::cos(angle / 2), axis[0] * factor, axis[1] * factor, axis[2] * factor};
}
}

int main(int argc, char **argv) try
{
    const QCoreApplication app(argc, argv);
    if (app.arguments().size() != 2) {
        std::fputs("Usage: camera-axis-images CALIBRATION_JSON\n", stderr);
        return 2;
    }
    QFile file(app.arguments().at(1));
    if (!file.open(QIODevice::ReadOnly)) {
        std::fputs("Could not open the calibration manifest.\n", stderr);
        return 2;
    }
    const QJsonDocument manifest = QJsonDocument::fromJson(file.readAll());
    if (!manifest.isObject()) {
        return 2;
    }
    const QDir directory = QFileInfo(file).absoluteDir();
    const QJsonObject settings = manifest.object();
    const bool bootClock = settings.value("frameClock").toString() == "boottime";
    std::optional<eis::GyroLog> gyro;
    const eis::CalibrationTiming timing{nanoseconds(settings.value("maximumGyroGapNs")),
                                        nanoseconds(settings.value("stationaryWindowNs")),
                                        number(settings.value("maximumEndpointRadPerSecond"))};
    if (settings.contains("gyroLog")) {
        gyro = loadGyro(directory, settings.value("gyroLog").toString());
        if (!gyro || !bootClock) {
            std::fputs("Gyro scans and chart frames must share a valid BOOTTIME capture.\n", stderr);
            return 1;
        }
    }
    const QJsonObject lens = settings.value("intrinsics").toObject();
    const eis::Intrinsics intrinsics{number(lens.value("fx")), number(lens.value("fy")),
                                     number(lens.value("cx")), number(lens.value("cy"))};
    std::optional<LensCorrection> lensCorrection;
    if (settings.contains("distortion")) {
        const QJsonArray coefficients = settings.value("distortion").toArray();
        const QSize size(settings.value("width").toInt(), settings.value("height").toInt());
        if (coefficients.size() != 5 || size.isEmpty() || !std::isfinite(intrinsics.fx)
            || !std::isfinite(intrinsics.fy) || !(intrinsics.fx > 0) || !(intrinsics.fy > 0)
            || !std::isfinite(intrinsics.cx) || !std::isfinite(intrinsics.cy)) {
            std::fputs("Invalid distortion parameters or calibration image size.\n", stderr);
            return 2;
        }
        cv::Vec<double, 5> distortion;
        for (int i = 0; i < 5; ++i) {
            distortion[i] = number(coefficients[i]);
            if (!std::isfinite(distortion[i])) {
                return 2;
            }
        }
        lensCorrection = LensCorrection{size, {intrinsics.fx, 0, intrinsics.cx, 0, intrinsics.fy, intrinsics.cy, 0, 0, 1},
                                        distortion};
    }
    std::optional<Checkerboard> checkerboard;
    if (settings.contains("checkerboard")) {
        const auto board = settings.value("checkerboard").toObject();
        const cv::Size size(board.value("columns").toInt(), board.value("rows").toInt());
        const double maxPoseError = board.value("maximumPoseRmsPixels").toDouble();
        const double minPoseSeparation = board.value("minimumPoseRmsSeparation").toDouble();
        const double maxRotation = board.value("maximumRotationErrorRadians").toDouble();
        const double rotationSeparation = board.value("minimumRotationRmsSeparation").toDouble();
        // Opposite dimension parity gives different checker colours at opposite ends.
        if (!lensCorrection || size.width < 3 || size.width > 32 || size.height < 3 || size.height > 32
            || size.width % 2 == size.height % 2 || !std::isfinite(maxPoseError) || !(maxPoseError > 0)
            || !std::isfinite(minPoseSeparation) || !(minPoseSeparation > 0) || !std::isfinite(maxRotation)
            || !(maxRotation > 0) || !std::isfinite(rotationSeparation) || !(rotationSeparation > 0)) {
            std::fputs("Checkerboard axes require calibrated optics, opposite-parity dimensions and fit limits.\n", stderr);
            return 2;
        }
        checkerboard = Checkerboard{size, eis::checkerboardPoints(size), maxPoseError, minPoseSeparation,
                                     maxRotation, rotationSeparation};
    }
    const QJsonArray input = settings.value("trials").toArray();
    const bool separateGyro = std::any_of(input.begin(), input.end(), [](const auto &entry) {
        return entry.toObject().contains("gyroLog");
    });
    if (separateGyro && (gyro || !bootClock)) {
        std::fputs("Separate gyro logs require BOOTTIME and no shared log.\n", stderr);
        return 1;
    }
    if (settings.contains("delaySearch")) {
        const auto search = settings.value("delaySearch").toObject();
        const auto mapping = settings.value("signedMapping").toArray();
        if (!checkerboard || !separateGyro || mapping.size() != 3) return 2;
        const auto axes = eis::CameraAxes::fromSignedAxes({mapping[0].toInt(), mapping[1].toInt(), mapping[2].toInt()});
        if (!axes) return 2;
        std::vector<eis::DelayTrial> turns;
        for (const auto &entry : input) {
            const auto trial = entry.toObject();
            const auto log = loadGyro(directory, trial.value("gyroLog").toString());
            const auto pose = [&](const char *field) {
                const QImage image(directory.filePath(trial.value(QLatin1StringView(field)).toString()));
                return checkerboardOrientation(image, *checkerboard, *lensCorrection);
            };
            const auto first = pose("reference"), last = pose("observed");
            if (!log || !first || !last || !trial.value("verification").isBool()) return 1;
            eis::DelayTrial turn{{}, nanoseconds(trial.value("firstCompletionNs")),
                nanoseconds(trial.value("lastCompletionNs")), relativeRotation(*first, *last),
                trial.value("verification").toBool()};
            for (const auto &sample : log->data) turn.samples.push_back(axes->align(sample));
            turns.push_back(std::move(turn));
        }
        const auto fit = eis::fitDelay(turns, {nanoseconds(search.value("lowerNs")), nanoseconds(search.value("upperNs")),
            nanoseconds(search.value("stepNs")), timing.maximumGyroGapNs,
            number(search.value("maximumErrorRadians")), number(search.value("minimumSeparationRadians"))});
        if (!fit) {
            std::fputs("Exposure delay lacks a unique fit or failed verification.\n", stderr);
            return 1;
        }
        const QJsonObject output{{"exposureToCompletionNs", int(fit->delayNs)},
                                 {"trainingRmsRadians", fit->trainingRms}, {"verificationRmsRadians", fit->verificationRms}};
        std::puts(QJsonDocument(output).toJson(QJsonDocument::Compact).constData());
        return 0;
    }
    std::vector<Matches> matches;
    std::vector<eis::CameraRotationTrial> trials;
    std::vector<eis::CameraOrientationTrial> orientations;
    matches.reserve(static_cast<std::size_t>(input.size()));
    trials.reserve(static_cast<std::size_t>(input.size()));
    for (const auto &entry : input) {
        const auto trial = entry.toObject();
        const QImage reference(directory.filePath(trial.value("reference").toString()));
        const QImage observed(directory.filePath(trial.value("observed").toString()));
        std::optional<eis::Rotation> rotation;
        if (gyro || separateGyro) {
            if (trial.contains("gyroRotation")) {
                std::fputs("Use timed gyro scans or a supplied rotation for every trial.\n", stderr);
                return 1;
            }
            const auto individual = separateGyro ? loadGyro(directory, trial.value("gyroLog").toString()) : std::nullopt;
            const auto &log = separateGyro ? individual : gyro;
            if (log) {
                rotation = eis::gyroRotationBetweenChartFrames(*log, nanoseconds(trial.value("referenceBoottimeNs")),
                                                               nanoseconds(trial.value("observedBoottimeNs")), timing);
            }
        } else {
            const auto values = trial.value("gyroRotation").toArray();
            if (values.size() == 4) {
                rotation = eis::Rotation{number(values[0]), number(values[1]), number(values[2]), number(values[3])};
            }
        }
        if (!rotation) {
            std::fputs("A trial lacks continuous gyro coverage and stationary chart frames.\n", stderr);
            return 1;
        }
        if (checkerboard) {
            const auto first = checkerboardOrientation(reference, *checkerboard, *lensCorrection);
            const auto second = checkerboardOrientation(observed, *checkerboard, *lensCorrection);
            if (!first || !second) {
                std::fputs("A trial lacks a unique, well-fitted checkerboard pose.\n", stderr);
                return 1;
            }
            orientations.push_back({*rotation, relativeRotation(*first, *second)});
        } else {
            const auto found = matchChart(reference, observed, lensCorrection);
            if (!found) {
                std::fputs("A trial has no usable chart.\n", stderr);
                return 1;
            }
            matches.push_back(*found);
            trials.push_back({*rotation, matches.back()});
        }
    }
    QJsonObject result;
    if (checkerboard) {
        const auto fit = eis::fitCameraOrientations(orientations, checkerboard->maximumRotationErrorRadians,
                                                    checkerboard->minimumRotationRmsSeparation);
        if (!fit) {
            std::fputs("No unique camera axis mapping fits the checkerboard rotations.\n", stderr);
            return 1;
        }
        const auto [x, y, z] = fit->signedMapping;
        result = {{"signedMapping", QJsonArray{x, y, z}},
                  {"maximumRotationErrorRadians", fit->maximumRadians}, {"rmsRotationErrorRadians", fit->rmsRadians}};
    } else {
        const auto fit = eis::fitCameraAxes(intrinsics, trials, number(settings.value("maximumPixelError")),
                                            number(settings.value("minimumRmsSeparation")));
        if (!fit) {
            std::fputs("No unique camera axis mapping fits the trials.\n", stderr);
            return 1;
        }
        const auto [x, y, z] = fit->signedMapping;
        result = {{"signedMapping", QJsonArray{x, y, z}},
                  {"maximumPixelError", fit->maximumPixelError}, {"rmsPixelError", fit->rmsPixelError}};
    }
    std::fputs(QJsonDocument(result).toJson(QJsonDocument::Compact).constData(), stdout);
    std::putchar('\n');
} catch (const cv::Exception &error) {
    std::fprintf(stderr, "Optical axis fitting failed: %s\n", error.what());
    return 1;
}
