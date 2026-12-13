// SPDX-License-Identifier: GPL-2.0-or-later
#include "checkerboard.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>

#include <opencv2/calib3d.hpp>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <optional>
#include <vector>

namespace
{
using Corners = std::vector<cv::Point2f>;

std::optional<std::vector<Corners>> loadViews(const QDir &directory, const QJsonArray &images,
                                              cv::Size board, cv::Size &imageSize)
{
    std::vector<Corners> views;
    for (const auto &entry : images) {
        const QImage image(directory.filePath(entry.toString()));
        if (image.isNull() || (imageSize.area() && imageSize != cv::Size(image.width(), image.height()))) {
            return {};
        }
        imageSize = {image.width(), image.height()};
        auto points = eis::checkerboardCorners(image, board);
        if (!points) {
            return {};
        }
        views.push_back(std::move(*points));
    }
    return views;
}

bool hasDifferentTilts(const std::vector<cv::Mat> &rotations)
{
    std::vector<cv::Vec3d> normals;
    for (const auto &rotation : rotations) {
        cv::Matx33d matrix;
        cv::Rodrigues(rotation, matrix);
        normals.push_back({matrix(0, 2), matrix(1, 2), matrix(2, 2)});
    }
    for (std::size_t i = 1; i < normals.size(); ++i) {
        const cv::Vec3d direction = normals[i] - normals[0];
        for (std::size_t j = 1; j < i; ++j) {
            if (cv::norm(direction.cross(normals[j] - normals[0])) >= 0.025) {
                return true;
            }
        }
    }
    return false;
}

std::optional<double> holdoutRms(const std::vector<cv::Point3f> &board, const Corners &points,
                                 const cv::Matx33d &camera, const cv::Vec<double, 5> &distortion)
{
    cv::Vec3d rotation, translation;
    if (!cv::solvePnP(board, points, camera, distortion, rotation, translation) || translation[2] <= 0) {
        return {};
    }
    Corners projected;
    cv::projectPoints(board, rotation, translation, camera, distortion, projected);
    return cv::norm(points, projected, cv::NORM_L2) / std::sqrt(static_cast<double>(board.size()));
}
}

int main(int argc, char **argv)
{
    const QCoreApplication app(argc, argv);
    if (app.arguments().size() != 2) {
        std::fputs("Usage: camera-lens-calibration CHECKERBOARD_MANIFEST_JSON\n", stderr);
        return 2;
    }
    QFile input(app.arguments().at(1));
    if (!input.open(QIODevice::ReadOnly)) {
        return 2;
    }
    const QJsonDocument document = QJsonDocument::fromJson(input.readAll());
    if (!document.isObject()) {
        return 2;
    }
    const auto config = document.object();
    const auto training = config.value("trainingImages").toArray();
    const auto validation = config.value("verificationImages").toArray();
    const cv::Size board(config.value("columns").toInt(), config.value("rows").toInt());
    const double maximumRms = config.value("maximumRmsPixels").toDouble();
    if (board.width < 3 || board.height < 3 || training.size() < 6 || validation.isEmpty()
        || !(maximumRms > 0) || !std::isfinite(maximumRms)) {
        std::fputs("Expected a checkerboard size, six training images, withheld views and a pixel RMS target.\n", stderr);
        return 2;
    }
    const QDir directory = QFileInfo(input).absoluteDir();
    cv::Size imageSize;
    const auto trainingViews = loadViews(directory, training, board, imageSize);
    const auto validationViews = loadViews(directory, validation, board, imageSize);
    if (!trainingViews || !validationViews) {
        std::fputs("A checkerboard was missing or the input resolutions differed.\n", stderr);
        return 1;
    }

    const auto points = eis::checkerboardPoints(board);
    std::vector<std::vector<cv::Point3f>> objects(trainingViews->size(), points);
    cv::Matx33d camera;
    cv::Vec<double, 5> distortion;
    std::vector<cv::Mat> rotations, translations;
    try {
        const double fit = cv::calibrateCamera(objects, *trainingViews, imageSize, camera, distortion, rotations, translations);
        if (!cv::checkRange(camera) || !cv::checkRange(distortion) || camera(0, 0) <= 0 || camera(1, 1) <= 0
            || !(fit <= maximumRms) || !hasDifferentTilts(rotations)) {
            std::fputs("The calibration lacked independent tilts or exceeded the training error target.\n", stderr);
            return 1;
        }
        double verify = 0;
        for (const auto &view : *validationViews) {
            const auto error = holdoutRms(points, view, camera, distortion);
            if (!error || !(*error <= maximumRms)) {
                std::fputs("A withheld view exceeded the calibration error target.\n", stderr);
                return 1;
            }
            verify = std::max(verify, *error);
        }
        QJsonArray coefficients;
        for (double coefficient : distortion.val) {
            coefficients.append(coefficient);
        }
        const QJsonObject lens{{"fx", camera(0, 0)}, {"fy", camera(1, 1)}, {"cx", camera(0, 2)}, {"cy", camera(1, 2)}};
        const QJsonObject result{{"intrinsics", lens}, {"distortion", coefficients}, {"width", imageSize.width},
                                 {"height", imageSize.height}, {"fitRmsPixels", fit}, {"verificationRmsPixels", verify}};
        std::fputs(QJsonDocument(result).toJson(QJsonDocument::Compact).constData(), stdout);
        std::putchar('\n');
    } catch (const cv::Exception &error) {
        std::fprintf(stderr, "Optical calibration failed: %s\n", error.what());
        return 1;
    }
}
