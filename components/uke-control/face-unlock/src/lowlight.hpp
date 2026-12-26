// SPDX-License-Identifier: MIT
#pragma once
#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <optional>
#include <opencv2/core.hpp>
#include <gst/gst.h>

namespace uke::face {

// Meter a sparse grid on the unmodified BGR localization image. The centre
// covers a likely face before detection. A small bright window cannot dominate
// the median, and the outer frame still participates in highlight protection.
struct LightMeter {
    int median, spread, highlights;
    static LightMeter read(const cv::Mat &image)
    {
        std::array<int, 256> histogram{};
        int total = 0, center = 0, bright = 0;
        for (int y = 4; y < image.rows; y += 8) {
            const auto *row = image.ptr<cv::Vec3b>(y);
            for (int x = 4; x < image.cols; x += 8) {
                const auto &p = row[x];
                const int luma = (29 * p[0] + 150 * p[1] + 77 * p[2] + 128) >> 8;
                ++total;
                bright += luma >= 233;
                if (x >= image.cols / 4 && x < image.cols * 3 / 4 &&
                    y >= image.rows / 4 && y < image.rows * 3 / 4) {
                    ++histogram[luma];
                    ++center;
                }
            }
        }
        const auto percentile = [&](int percent) {
            int sum = 0;
            for (int i = 0; i < 256; ++i) {
                sum += histogram[i];
                if (100 * sum >= percent * center)
                    return i;
            }
            return 255;
        };
        return {percentile(50), percentile(90) - percentile(10), 100 * bright / std::max(1, total)};
    }
};

// Preserve black and white. Cap amplification of read noise in very dark scenes.
inline cv::Mat dimCurve(double level)
{
    constexpr double target = 85;
    const double gain = std::clamp(target * (255 - level) / ((255 - target) * std::max(1., level)), 1., 4.5);
    cv::Mat lut(1, 256, CV_8U);
    for (int i = 0; i < 256; ++i)
        lut.at<uchar>(i) = cv::saturate_cast<uchar>(i * gain / (1 + (gain - 1) * i / 255.));
    return lut;
}

inline cv::Mat localizeLight(const cv::Mat &frame, const LightMeter &meter)
{
    if (meter.median >= 62 || meter.median < 7 || meter.spread < 8)
        return frame;
    cv::Mat corrected;
    cv::LUT(frame, dimCurve(meter.median), corrected);
    return corrected;
}

// Half-stop steps on the private front stream only. Never set shutter, analogue
// gain or frame duration manually. Give the ISP time to settle between changes.
class FaceExposure {
    using Time = std::chrono::steady_clock::time_point;
    std::atomic<int> pending{-1};
    int steps = 0;
    std::optional<Time> dimSince;
    Time nextChange{};

    static GstPadProbeReturn update(GstPad *pad, GstPadProbeInfo *, gpointer data)
    {
        const int value = static_cast<FaceExposure *>(data)->pending.exchange(-1);
        if (value >= 0) {
            if (auto *src = gst_pad_get_parent_element(pad)) {
                g_object_set(src, "exposure-value", 0.5 * value, nullptr);
                gst_object_unref(src);
            }
        }
        return GST_PAD_PROBE_OK;
    }
public:
    // Change controls on the source streaming thread between requests.
    void attach(GstElement *pipeline)
    {
        auto *src = gst_bin_get_by_name(GST_BIN(pipeline), "face_sensor");
        if (!src)
            return;
        const auto *prop = g_object_class_find_property(G_OBJECT_GET_CLASS(src), "exposure-value");
        if (prop && (prop->flags & G_PARAM_WRITABLE) && G_PARAM_SPEC_VALUE_TYPE(prop) == G_TYPE_FLOAT) {
            if (auto *pad = gst_element_get_static_pad(src, "src")) {
                gst_pad_add_probe(pad, GST_PAD_PROBE_TYPE_BUFFER, update, this, nullptr);
                gst_object_unref(pad);
            }
        }
        gst_object_unref(src);
    }

    int meter(const LightMeter &light, Time now)
    {
        using namespace std::chrono_literals;
        const bool clipped = light.highlights >= 8;
        if (clipped || light.median >= 96) {
            dimSince.reset();
            if (steps && (clipped || now >= nextChange)) {
                steps = 0;
                nextChange = now + 450ms;
                pending.store(steps);
            }
        } else if (light.median < 52 && light.highlights < 3) {
            if (!dimSince)
                dimSince = now;
            if (steps < 2 && now >= nextChange && now - *dimSince >= 80ms) {
                ++steps;
                nextChange = now + 350ms;
                pending.store(steps);
            }
        } else {
            dimSince.reset();
        }
        return steps;
    }
};
}
