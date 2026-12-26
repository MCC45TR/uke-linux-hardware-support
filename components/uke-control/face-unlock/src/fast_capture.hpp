// SPDX-License-Identifier: MIT
#pragma once

#include <array>
#include <chrono>
#include <ctime>
#include <stdexcept>
#include <cstdio>
#include <memory>
#include <string_view>
#include <systemd/sd-bus.h>
#include <sys/stat.h>
#include <opencv2/imgproc.hpp>
#if defined(__aarch64__)
#include <arm_neon.h>
#endif

namespace uke::face {

// The front module is inverted in the tablet's normal display orientation.
// SensorProxy supplies only a search hint. Never trust it for a match.
constexpr std::size_t firstView(std::string_view value)
{
    if (value == "bottom-up") return 1;
    if (value == "right-up") return 2;
    if (value == "left-up") return 3;
    return 0;
}

inline bool ambientDim(sd_bus *bus)
{
    constexpr auto proxy = "net.hadess.SensorProxy";
    auto read = [&](const char *key, const char *type, auto *out) {
        sd_bus_message *query = nullptr;
        if (sd_bus_message_new_method_call(bus, &query, proxy, "/net/hadess/SensorProxy",
                                          "org.freedesktop.DBus.Properties", "Get") < 0)
            return false;
        std::unique_ptr<sd_bus_message, decltype(&sd_bus_message_unref)> req(query, sd_bus_message_unref);
        sd_bus_message *result = nullptr;
        if (sd_bus_message_set_auto_start(query, 0) < 0 ||
            sd_bus_message_append(query, "ss", proxy, key) < 0 ||
            sd_bus_call(bus, query, 8000, nullptr, &result) < 0)
            return false;
        std::unique_ptr<sd_bus_message, decltype(&sd_bus_message_unref)> reply(result, sd_bus_message_unref);
        if constexpr (std::is_same_v<decltype(out), const char **>)
            return sd_bus_message_read(result, "v", type, out) > 0 && *out && std::string_view(*out) == "lux";
        return sd_bus_message_read(result, "v", type, out) > 0;
    };
    double lux = -1;
    int available = 0;
    const char *unit = nullptr;
    return read("HasAmbientLight", "b", &available) && available &&
           read("LightLevelUnit", "s", &unit) && read("LightLevel", "d", &lux) && lux >= 0 && lux < 12;
}

inline std::size_t displayHint(bool *dim = nullptr)
{
    sd_bus *raw = nullptr;
    if (sd_bus_open_system(&raw) < 0)
        return 0;
    std::unique_ptr<sd_bus, decltype(&sd_bus_unref)> bus(raw, sd_bus_unref);
    if (dim) *dim = ambientDim(raw);
    sd_bus_message *query = nullptr;
    constexpr auto proxy = "net.hadess.SensorProxy";
    if (sd_bus_message_new_method_call(raw, &query, proxy, "/net/hadess/SensorProxy",
                                       "org.freedesktop.DBus.Properties", "Get") < 0)
        return 0;
    std::unique_ptr<sd_bus_message, decltype(&sd_bus_message_unref)> request(query, sd_bus_message_unref);
    sd_bus_message *result = nullptr;
    if (sd_bus_message_set_auto_start(query, 0) < 0 ||
        sd_bus_message_append(query, "ss", proxy, "AccelerometerOrientation") < 0 ||
        sd_bus_call(raw, query, 15000, nullptr, &result) < 0)
        return 0;
    std::unique_ptr<sd_bus_message, decltype(&sd_bus_message_unref)> reply(result, sd_bus_message_unref);
    const char *value = nullptr;
    return sd_bus_message_read(result, "v", "s", &value) > 0 && value ? firstView(value) : 0;
}

// Exact equivalent of the 4x4 RGBx INTER_AREA stage. No changes to the
// native crops, low-light processing or second (linear) resampling step.
inline void quarterFrame(const cv::Mat &source, cv::Mat &dest)
{
    const cv::Size size(source.cols / 4, source.rows / 4);
#if defined(__aarch64__)
    if (source.type() == CV_8UC4 && source.cols % 8 == 0 && source.rows % 4 == 0) {
        dest.create(size, CV_8UC4);
        cv::parallel_for_(cv::Range(0, size.height), [&](const cv::Range &rows) {
            const auto stride = source.step[0];
            for (int y = rows.start; y < rows.end; ++y) {
                const auto *line = source.ptr<unsigned char>(4 * y);
                auto *out = dest.ptr<unsigned char>(y);
                for (int x = 0; x < size.width; x += 2) {
                    const auto sum = [stride](const unsigned char *p) {
                        auto total = vdupq_n_u16(0);
                        for (int i = 0; i < 4; ++i) {
                            const auto row = vld1q_u8(p + i * stride);
                            total = vaddq_u16(total, vaddl_u8(vget_low_u8(row), vget_high_u8(row)));
                        }
                        return vadd_u16(vget_low_u16(total), vget_high_u16(total));
                    };
                    const auto s = vcombine_u16(sum(line + 16*x), sum(line + 16*x + 16));
                    // cvRound uses nearest-even, including exact half values.
                    const auto odd = vandq_u16(vshrq_n_u16(s, 4), vdupq_n_u16(1));
                    const auto bias = vaddq_u16(odd, vdupq_n_u16(7));
                    vst1_u8(out + 4*x, vshrn_n_u16(vaddq_u16(s, bias), 4));
                }
            }
        });
        return;
    }
#endif
    cv::resize(source, dest, size, 0, 0, cv::INTER_AREA);
}

inline void checkCapturePath()
{
    static_assert(firstView("normal") == 0 && firstView("bottom-up") == 1 &&
                  firstView("right-up") == 2 && firstView("left-up") == 3 && firstView("unknown") == 0);
    cv::Mat padded(68, 3272 + 13, CV_8UC4);
    cv::RNG rng(872);
    rng.fill(padded, cv::RNG::UNIFORM, 0, 256);
    auto image = padded(cv::Rect(3, 2, 3272, 64));
    cv::Mat expected, actual;
    cv::resize(image, expected, {818, 16}, 0, 0, cv::INTER_AREA);
    quarterFrame(image, actual);
    if (cv::norm(expected, actual, cv::NORM_INF) != 0)
        throw std::runtime_error("RGBx reduction changed localization pixels");
}

// A root-only, short-lived diagnostic switch. Emit timing only, never
// identities, scores, image data, orientation or challenge responses.
struct CaptureTiming {
    using Timer = std::chrono::steady_clock;
    const Timer::time_point begin = Timer::now();
    bool enabled = false;
    long ready = -1, first = -1, locate = -1, sequence = -1;
    explicit CaptureTiming(bool locking)
    {
        struct stat st{};
        if (locking && lstat("/run/uke-face-unlock/timing", &st) == 0 &&
            st.st_uid == 0 && S_ISREG(st.st_mode) && !(st.st_mode & 0077)) {
            const auto age = std::time(nullptr) - st.st_mtime;
            enabled = age >= 0 && age < 900;
        }
    }
    long elapsed() const { return std::chrono::duration_cast<std::chrono::milliseconds>(Timer::now() - begin).count(); }
    ~CaptureTiming()
    {
        if (enabled)
            std::fprintf(stderr, "Face timing ms prepared=%ld first_buffer=%ld localized=%ld samples=%ld total=%ld\n",
                         ready, first, locate, sequence, elapsed());
    }
};
}
