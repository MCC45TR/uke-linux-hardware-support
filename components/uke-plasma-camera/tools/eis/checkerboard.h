// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#include <QImage>

#include <opencv2/calib3d.hpp>

#include <optional>
#include <vector>

namespace eis
{
inline std::vector<cv::Point3f> checkerboardPoints(cv::Size size)
{
    std::vector<cv::Point3f> points;
    for (int y = 0; y < size.height; ++y) {
        for (int x = 0; x < size.width; ++x) {
            points.emplace_back(static_cast<float>(x), static_cast<float>(y), 0);
        }
    }
    return points;
}

inline std::optional<std::vector<cv::Point2f>> checkerboardCorners(const QImage &image, cv::Size size)
{
    const QImage grey = image.convertToFormat(QImage::Format_Grayscale8);
    if (grey.isNull()) {
        return {};
    }
    const cv::Mat pixels(grey.height(), grey.width(), CV_8UC1, const_cast<uchar *>(grey.constBits()),
                         static_cast<std::size_t>(grey.bytesPerLine()));
    std::vector<cv::Point2f> corners;
    if (!cv::findChessboardCornersSB(pixels, size, corners, cv::CALIB_CB_NORMALIZE_IMAGE)) {
        return {};
    }
    return corners;
}
}
