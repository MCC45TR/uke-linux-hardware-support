// SPDX-License-Identifier: MIT
#pragma once

#include "lowlight.hpp"
#include "protocol.hpp"
#include <opencv2/imgproc.hpp>
#include <sys/socket.h>

namespace uke::face {

// Only the first pass uses the global meter. Prefer the interior of a single
// located face while preserving full-scene highlight protection.
inline LightMeter subjectLight(const cv::Mat &view, const cv::Mat &faces, LightMeter scene)
{
    if (faces.rows != 1 || faces.cols != 15 || !cv::checkRange(faces))
        return scene;
    const auto *f = faces.ptr<float>();
    if (f[2] < 90 || f[3] < 90 || f[2] > view.cols * 1.2 || f[3] > view.rows * 1.2
        || std::abs(f[0]) > view.cols || std::abs(f[1]) > view.rows)
        return scene;
    auto roi = cv::Rect(cvRound(f[0]), cvRound(f[1]), cvRound(f[2]), cvRound(f[3]))
             & cv::Rect(0, 0, view.cols, view.rows);
    if (roi.width < 64 || roi.height < 64)
        return scene;
    auto local = LightMeter::read(view(roi));
    local.highlights = std::max(scene.highlights, local.highlights);
    return local;
}

// Use only after a detector miss. Noise filtering and local contrast
// enhancement are never applied to identity, eye or presentation crops.
inline cv::Mat shadowSearch(const cv::Mat &view)
{
    cv::Mat filtered, ycc, y;
    cv::GaussianBlur(view, filtered, {3, 3}, 0.75);
    cv::cvtColor(filtered, ycc, cv::COLOR_BGR2YCrCb);
    cv::extractChannel(ycc, y, 0);
    cv::createCLAHE(1.8, {8, 8})->apply(y, y);
    cv::insertChannel(y, ycc, 0);
    cv::cvtColor(ycc, filtered, cv::COLOR_YCrCb2BGR);
    return filtered;
}

class ScreenFill {
    using Time = std::chrono::steady_clock::time_point;
    int level = 0;
    unsigned sent = 0;
    std::optional<Time> dark;
    Time next{};
public:
    // A small first step, then one stronger step only if the camera still
    // needs light. A wide dead band prevents self-induced flicker.
    int update(LightMeter light, Time t, bool lowLux)
    {
        using namespace std::chrono_literals;
        if (sent >= maxFillChanges)
            return -1;
        int target = level;
        if (light.highlights >= 8 || light.median >= 125) {
            dark.reset();
            target = 0;
        } else if (t < next) {
            return -1;
        } else if (light.median < 48 && light.highlights < 3) {
            if (!dark) dark = t;
            if (!level && (lowLux || t - *dark >= 85ms))
                target = 1;
            else if (level == 1 && light.median < 36)
                target = 2;
        } else {
            dark.reset();
        }
        if (target == level)
            return -1;
        next = t + (target ? 420ms : 900ms);
        level = target;
        ++sent;
        return level;
    }
    void notify(int fd, LightMeter light, Time now, bool lowLux)
    {
        const auto value = update(light, now, lowLux);
        if (value < 0) return;
        const std::uint32_t packet[]{fillMagic, static_cast<std::uint32_t>(value)};
        send(fd, packet, sizeof(packet), MSG_NOSIGNAL | MSG_DONTWAIT);
    }
};
}
