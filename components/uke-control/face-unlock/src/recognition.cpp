// SPDX-License-Identifier: MIT
#include "recognition.hpp"
#include "liveness.hpp"
#include "lowlight.hpp"
#include "fast_capture.hpp"
#include "fill.hpp"
#include <future>
#include <thread>
#include <opencv2/core/ocl.hpp>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstring>
#include <span>
#include <stdexcept>
#include <memory>
#include <numeric>
#include <string>
#include <vector>
#include <opencv2/dnn.hpp>
#include <opencv2/imgproc.hpp>
#include <opencv2/objdetect/face.hpp>
#include <sys/random.h>
#include <sys/socket.h>
#include <gst/app/gstappsink.h>
#include <gst/video/video.h>

namespace uke::face {
namespace {

using Clock = std::chrono::steady_clock;
using namespace std::chrono_literals;
constexpr int width = 640;
constexpr int height = 480;
// OV08D10 full-array readout through the fitted software ISP.
constexpr int captureWidth = 3272;
constexpr int captureHeight = 2460;
constexpr char camera[] = "/base/soc/qcom,qupv3_1_geni_se@8c0000/i2c@880000/camera@10";
constexpr double matchThreshold = 0.55;
constexpr float liveThreshold = 0.90F;
constexpr auto collectionTime = 7s;
constexpr auto motionFrameGap = 1s;
constexpr auto captureSpacing = 100ms;
constexpr auto blinkIdentitySpacing = 100ms;

struct FacePose {
    cv::Point2f left, right, horizontal;
    float distance;
    float yaw;
    bool noseBetweenEyes;
};

std::optional<FacePose> pose(const cv::Mat &face)
{
    const auto point = [&face](int index) {
        return cv::Point2f(face.at<float>(index), face.at<float>(index + 1));
    };
    auto left = point(4), right = point(6);
    if (left.x > right.x)
        std::swap(left, right);
    const auto axis = right - left;
    const auto distance = static_cast<float>(cv::norm(axis));
    if (distance < 30.0F)
        return {};
    const auto horizontal = axis / distance;
    if (std::abs(horizontal.y) > 0.40F)
        return {};
    const auto midline = (left + right) / 3.0F + (point(10) + point(12)) / 6.0F;
    const float nose = (point(8) - left).dot(horizontal);
    return FacePose{left, right, horizontal, distance, (point(8) - midline).dot(horizontal) / distance,
                    nose > 0.0F && nose < distance};
}

bool readyForCapture(const FacePose &head, bool challenge)
{
    // The blink detector needs a forward baseline for its movement sequence.
    // Passive recognition aligns the crop from the landmarks independently.
    return challenge ? std::abs(head.yaw) <= 0.18F : head.noseBetweenEyes;
}

class EnrollmentHints {
public:
    Framing update(Framing state, Clock::time_point now)
    {
        if (state != candidate_) {
            candidate_ = state;
            since_ = now;
        }
        // Show progress, movement instructions and competing faces at once.
        // Wait for a persistent placement problem before interrupting them.
        if (state == Framing::multiple || (state >= Framing::holdStill && state <= Framing::finishing)
            || now - since_ >= 350ms)
            visible_ = state;
        return visible_;
    }
private:
    Clock::time_point since_{};
    Framing candidate_ = Framing::searching, visible_ = Framing::searching;
};

class PlacementHints {
public:
    explicit PlacementHints(Clock::time_point start) : next_(start + 1s) {}

    bool due(Framing state, Clock::time_point now)
    {
        if (state != candidate_) {
            candidate_ = state;
            since_ = now;
            return false;
        }
        if (!placementPrompt(state) || now < next_ || now - since_ < 350ms
            || state == last_ || count_ >= 2)
            return false;
        last_ = state;
        next_ = now + 2s;
        ++count_;
        return true;
    }
private:
    Clock::time_point next_, since_{};
    Framing candidate_ = Framing::searching, last_ = Framing::searching;
    unsigned count_{};
};

// Map YuNet's upright rectangle and five landmarks back into the original
// RGBx buffer. SFace can align the native pixels directly from these points.
cv::Mat nativeFace(const cv::Mat &faces, int rotation)
{
    const bool portrait = rotation == cv::ROTATE_90_CLOCKWISE || rotation == cv::ROTATE_90_COUNTERCLOCKWISE;
    const auto map = [&](float x, float y) {
        if (rotation == cv::ROTATE_180) {
            x = width - 1 - x;
            y = height - 1 - y;
        } else if (portrait) {
            std::swap(x, y);
            if (rotation == cv::ROTATE_90_CLOCKWISE)
                y = height - 1 - y;
            else
                x = width - 1 - x;
        }
        return cv::Point2f((x + 0.5F) * captureWidth / width - 0.5F,
                           (y + 0.5F) * captureHeight / height - 0.5F);
    };
    auto result = faces.clone();
    auto *v = result.ptr<float>();
    const auto center = map(v[0] + (v[2] - 1) / 2, v[1] + (v[3] - 1) / 2);
    if (portrait)
        std::swap(v[2], v[3]);
    v[2] *= static_cast<float>(captureWidth) / width;
    v[3] *= static_cast<float>(captureHeight) / height;
    v[0] = center.x - (v[2] - 1) / 2;
    v[1] = center.y - (v[3] - 1) / 2;
    for (int i = 4; i < 14; i += 2) {
        const auto point = map(v[i], v[i + 1]);
        v[i] = point.x;
        v[i + 1] = point.y;
    }
    return result;
}

// Calculate one bounded shadow curve from the visible face, before any
// classification. No retry with alternate exposures after a failed check.
cv::Mat shadowCurve(const cv::Mat &image, const cv::Mat &face)
{
    const auto region = cv::Rect(cvRound(face.at<float>(0) + 0.15F * face.at<float>(2)),
                                 cvRound(face.at<float>(1) + 0.15F * face.at<float>(3)),
                                 cvRound(face.at<float>(2) * 0.70F), cvRound(face.at<float>(3) * 0.70F))
        & cv::Rect(0, 0, image.cols, image.rows);
    if (region.empty())
        return {};
    const auto luminance = [](const cv::Mat &area) {
        const auto mean = cv::mean(area);
        return mean[0] * 0.114 + mean[1] * 0.587 + mean[2] * 0.299;
    };
    const double level = luminance(image(region));
    if (level >= 100 || level < 10 || (level >= 70 && luminance(image) < level + 12))
        return {};
    if (level < 55)
        return dimCurve(level);
    const auto lift = std::min(0.85, (100 - level) / (level * (1 - level / 255)));
    cv::Mat table(1, 256, CV_8U);
    for (int i = 0; i < 256; ++i)
        table.at<uchar>(i) = cv::saturate_cast<uchar>(i + lift * i * (1 - i / 255.0));
    return table;
}

struct Vision {
    explicit Vision(const std::filesystem::path &models, bool loadEyes = true)
        : detector(cv::FaceDetectorYN::create((models / "yunet.onnx").string(), "", {width, height}, 0.90F)),
          recognizer(cv::FaceRecognizerSF::create((models / "sface.onnx").string(), "")),
          liveness(cv::dnn::readNetFromONNX((models / "liveness.onnx").string())),
          mesh(loadEyes ? cv::dnn::readNetFromONNX((models / "mesh.onnx").string()) : cv::dnn::Net{})
    {
    }

    Aperture aperture(const cv::Mat &frame, const cv::Mat &face, const FacePose &head,
                      const cv::Mat &curve = {})
    {
        // Align the whole face so the model can locate eyelids independently
        // of the detector's approximate eye centers and of tablet roll.
        constexpr int side = 192;
        const float span = 1.5F * std::max(face.at<float>(2), face.at<float>(3));
        const auto center = cv::Point2f(face.at<float>(0) + face.at<float>(2) / 2,
                                        face.at<float>(1) + face.at<float>(3) / 2);
        const auto x = head.horizontal * (span / side);
        const cv::Point2f y(-x.y, x.x);
        const auto corner = center - (x + y) * ((side - 1) / 2.0F);
        const cv::Matx23f transform(x.x, y.x, corner.x, x.y, y.y, corner.y);
        cv::Mat crop;
        cv::warpAffine(frame, crop, transform, {side, side}, cv::INTER_LINEAR | cv::WARP_INVERSE_MAP,
                       cv::BORDER_REPLICATE);
        if (!curve.empty())
            cv::LUT(crop, curve, crop);
        mesh.setInput(cv::dnn::blobFromImage(crop, 1.0 / 255.0, {}, {}, true));
        std::vector<cv::Mat> output;
        mesh.forward(output, mesh.getUnconnectedOutLayersNames());
        if (output.size() != 2)
            throw std::runtime_error("Unexpected face mesh output count");
        if (output.front().total() == 1)
            std::swap(output[0], output[1]);
        const auto &points = output.front();
        const auto &presence = output.back();
        if (points.type() != CV_32F || points.total() != 468 * 3 || !points.isContinuous()
            || presence.type() != CV_32F || presence.total() != 1
            || !cv::checkRange(points) || !cv::checkRange(presence))
            throw std::runtime_error("Invalid face mesh output");
        if (*presence.ptr<float>() < 2.2F)
            return {};
        const auto point = [&](int i) {
            const auto *p = points.ptr<float>() + 3 * i;
            return cv::Point2f(p[0], p[1]);
        };
        const auto opening = [&](int a, int b, int c, int d, int e, int f) {
            const auto across = point(d) - point(a);
            const auto width2 = across.dot(across);
            if (width2 < 64 || width2 > 3600)
                return 0.0F;
            const auto gap = (point(f) - point(b) + point(e) - point(c)) * 0.5F;
            return static_cast<float>(std::abs(across.cross(gap)) / width2);
        };
        return {opening(33, 160, 158, 133, 153, 144), opening(362, 385, 387, 263, 373, 380)};
    }

    float liveProbability(const cv::Mat &frame, const cv::Mat &face, int rotation = -1, const cv::Mat &curve = {})
    {
        // Keep the model's 2.7× crop around the face, shifting it at the image edges.
        const float w = face.at<float>(2);
        const float h = face.at<float>(3);
        const float scale = std::min({2.7F, (frame.cols - 1.0F) / w, (frame.rows - 1.0F) / h});
        const int cropWidth = std::clamp(cvRound(w * scale), 1, frame.cols);
        const int cropHeight = std::clamp(cvRound(h * scale), 1, frame.rows);
        const int x = std::clamp(cvRound(face.at<float>(0) + (w - cropWidth) / 2), 0, frame.cols - cropWidth);
        const int y = std::clamp(cvRound(face.at<float>(1) + (h - cropHeight) / 2), 0, frame.rows - cropHeight);
        const auto crop = frame(cv::Rect(x, y, cropWidth, cropHeight));
        // The original MiniFASNet numpy ToTensor keeps BGR values in [0, 255].
        // This ONNX export contains the original weights and expects that range.
        cv::Mat input;
        // Average sensor pixels before reducing a multi-megapixel crop to
        // 80x80 so a few noisy pixels cannot dominate a dark frame.
        cv::resize(crop, input, {80, 80}, 0, 0, cv::INTER_AREA);
        if (input.channels() == 4)
            cv::cvtColor(input, input, cv::COLOR_RGBA2BGR);
        if (rotation >= 0)
            cv::rotate(input, input, rotation);
        if (!curve.empty())
            cv::LUT(input, curve, input);
        liveness.setInput(cv::dnn::blobFromImage(input));
        const auto scores = liveness.forward();
        if (scores.type() != CV_32F || scores.total() != 3 || !cv::checkRange(scores))
            throw std::runtime_error("Unexpected MiniFASNet output");
        // Original Silent-Face-Anti-Spoofing uses class 1 for a live face.
        const auto *logits = scores.ptr<float>();
        const auto upper = *std::max_element(logits, logits + 3);
        const auto first = std::exp(logits[0] - upper);
        const auto live = std::exp(logits[1] - upper);
        const auto third = std::exp(logits[2] - upper);
        return live / (first + live + third);
    }

    cv::Mat detect(const cv::Mat &frame, bool fast)
    {
        cv::Mat reduced;
        if (fast)
            cv::resize(frame, reduced, {}, 0.5, 0.5, cv::INTER_AREA);
        const auto &input = fast ? reduced : frame;
        cv::Mat faces;
        detector->setInputSize(input.size());
        detector->detect(input, faces);
        if (fast && faces.cols == 15) {
            auto geometry = faces.colRange(0, 14);
            geometry *= 2.0F;
        }
        return faces;
    }

    cv::Mat locate(const cv::Mat &frame, bool smallFirst)
    {
        // Very close faces can exceed YuNet's useful scale. Run a second
        // scale only on a miss, never replace a multiple-face detection.
        auto faces = detect(frame, smallFirst);
        return faces.empty() ? detect(frame, !smallFirst) : faces;
    }

    void sample(std::optional<Embedding> &result, const cv::Mat &frame, const cv::Mat &faces, const cv::Mat &curve)
    {
        if (faces.rows != 1 || faces.cols != 15 || !cv::checkRange(faces))
            return;
        const auto face = faces.row(0);
        const auto w = face.at<float>(2);
        const auto h = face.at<float>(3);
        if (w < 90 || h < 90 || w > frame.cols * 1.20F || h > frame.rows * 1.20F)
            return;
        cv::Mat crop, features;
        struct Clear {
            cv::Mat &mat;
            ~Clear()
            {
                if (!mat.empty() && mat.isContinuous())
                    explicit_bzero(mat.data, mat.total() * mat.elemSize());
            }
        } clearCrop{crop}, clearFeatures{features};
        recognizer->alignCrop(frame, face, crop);
        if (crop.channels() == 4)
            cv::cvtColor(crop, crop, cv::COLOR_RGBA2BGR);
        if (!curve.empty())
            cv::LUT(crop, curve, crop);
        recognizer->feature(crop, features);
        if (features.total() != Embedding{}.size() || features.type() != CV_32F
            || !features.isContinuous() || !cv::checkRange(features) || cv::norm(features) <= 0)
            return;
        cv::normalize(features, features);
        auto &output = result.emplace();
        std::copy_n(features.ptr<float>(), output.size(), output.begin());
    }

    void classify(std::optional<Embedding> &output, const cv::Mat &frame, const cv::Mat &face,
                  int rotation, const cv::Mat &curve, bool passive, bool concurrent)
    {
        if (!passive || !concurrent) {
            if (!passive || liveProbability(frame, face, rotation, curve) >= liveThreshold)
                sample(output, frame, face, curve);
            return;
        }
        // Independent networks read the same mapped, immutable frame. Join
        // even on exceptions before the caller clears output or unmaps it.
        auto presentation = std::async(std::launch::async, [&] {
            return liveProbability(frame, face, rotation, curve) >= liveThreshold;
        });
        sample(output, frame, face, curve);
        if (!presentation.get() && output) {
            explicit_bzero(output->data(), sizeof(Embedding));
            output.reset();
        }
    }

    cv::Ptr<cv::FaceDetectorYN> detector;
    cv::Ptr<cv::FaceRecognizerSF> recognizer;
    cv::dnn::Net liveness;
    cv::dnn::Net mesh;
};

Framing framing(const cv::Mat &frame, const cv::Mat &faces)
{
    if (faces.rows > 1)
        return Framing::multiple;
    if (faces.rows != 1 || faces.cols != 15 || !cv::checkRange(faces))
        return Framing::searching;
    const auto face = faces.row(0);
    const auto w = face.at<float>(2);
    const auto h = face.at<float>(3);
    if (w < 90 || h < 90)
        return Framing::closer;
    // A predicted box can extend past the hairline or chin. Check actual
    // landmarks against the entire camera image instead of an inset guide.
    if (w > frame.cols * 1.20F || h > frame.rows * 1.20F)
        return Framing::center;
    for (int i = 4; i < 14; i += 2) {
        const auto x = face.at<float>(i);
        const auto y = face.at<float>(i + 1);
        if (x < 0 || x >= frame.cols || y < 0 || y >= frame.rows)
            return Framing::center;
    }
    return Framing::checking;
}

bool dark(const cv::Mat &frame, const cv::Mat &faces)
{
    auto region = cv::Rect(0, 0, frame.cols, frame.rows);
    if (faces.rows == 1 && faces.cols == 15 && cv::checkRange(faces)) {
        const auto face = faces.row(0);
        const auto faceRect = cv::Rect(cvRound(face.at<float>(0)), cvRound(face.at<float>(1)),
                                       cvRound(face.at<float>(2)), cvRound(face.at<float>(3)));
        const auto visible = region & faceRect;
        if (!visible.empty())
            region = visible;
    }
    const auto average = cv::mean(frame(region));
    return average[0] * 0.114 + average[1] * 0.587 + average[2] * 0.299 < 43.0;
}

void preview(int connection, const cv::Mat &frame, int rotation, Framing state, std::size_t accepted,
             bool quality)
{
    const auto longEdge = quality ? qualityLong : previewLong;
    const auto shortEdge = quality ? qualityShort : previewShort;
    const bool portrait = rotation == cv::ROTATE_90_CLOCKWISE || rotation == cv::ROTATE_90_COUNTERCLOCKWISE;
    Preview header{.width = portrait ? shortEdge : longEdge, .height = portrait ? longEdge : shortEdge,
                   .framing = state, .accepted = static_cast<std::uint32_t>(accepted)};
    cv::Mat small;
    cv::resize(frame, small, {static_cast<int>(longEdge), static_cast<int>(shortEdge)}, 0, 0, cv::INTER_AREA);
    cv::Mat upright;
    if (rotation >= 0)
        cv::rotate(small, upright, rotation);
    else
        upright = small;
    cv::flip(upright, upright, 1);
    if (quality)
        cv::cvtColor(upright, upright, cv::COLOR_BGR2BGR565);
    iovec slices[]{
        {&header, sizeof(header)},
        {upright.data, quality ? qualityBytes : previewBytes},
    };
    msghdr message{};
    message.msg_iov = slices;
    message.msg_iovlen = std::size(slices);
    // A blocked preview consumer must never affect camera or authentication timing.
    sendmsg(connection, &message, MSG_NOSIGNAL | MSG_DONTWAIT);
}

bool showPrompt(int connection, Framing state)
{
    const std::uint32_t packet[]{Preview{}.magic, static_cast<std::uint32_t>(state)};
    return send(connection, packet, sizeof(packet), MSG_NOSIGNAL | MSG_DONTWAIT) == sizeof(packet);
}

struct StopPipeline {
    void operator()(GstElement *pipeline) const
    {
        gst_element_set_state(pipeline, GST_STATE_NULL);
        gst_object_unref(pipeline);
    }
};

struct MappedFrame {
    GstVideoFrame frame{};
    bool mapped{};
    ~MappedFrame() { if (mapped) gst_video_frame_unmap(&frame); }
};

}

bool matching(const Embedding &left, const Embedding &right)
{
    return std::inner_product(left.begin(), left.end(), right.begin(), 0.0) >= matchThreshold;
}

bool valid(const Template &value)
{
    return std::ranges::all_of(value, [](const Embedding &sample) {
        const auto norm = std::inner_product(sample.begin(), sample.end(), sample.begin(), 0.0);
        return std::isfinite(norm) && std::abs(norm - 1.0) < 0.001;
    }) && matching(value[0], value[1]) && matching(value[0], value[2]) && matching(value[1], value[2]);
}

namespace {
// Check the reference and the current sequence, including during motion.
bool matchesSequence(const Embedding &embedding, const Template *stored, const Template &samples, std::size_t accepted)
{
    const auto matches = [&](const auto &reference) { return matching(reference, embedding); };
    return (!stored || std::ranges::count_if(*stored, matches) >= 2)
        && std::ranges::all_of(std::span(samples.data(), accepted), matches);
}

class Captures {
public:
    std::size_t count = 0;

    bool add(Template &samples, const Embedding &embedding, GstClockTime timestamp)
    {
        if (count && (timestamp <= last || timestamp - last < 100 * GST_MSECOND))
            return false;
        if (count < samples.size()) {
            samples[count++] = embedding;
            last = timestamp;
        }
        return count == samples.size();
    }
private:
    GstClockTime last{};
};
}

// Direct, synthetic-only diagnostic. The authentication worker never sends a
// camera buffer, enrollment or embedding to the OpenCL device.
void benchmark(const std::filesystem::path &models)
{
    cv::setNumThreads(2);
    checkCapturePath();
    cv::Mat input(captureHeight, captureWidth, CV_8UC4), expected, result;
    cv::RNG rng(42);
    rng.fill(input, cv::RNG::UNIFORM, 0, 256);
    const cv::Size size(captureWidth / 4, captureHeight / 4);
    auto measure = [](auto run) {
        std::array<long, 5> times{};
        for (auto &time : times) {
            const auto start = Clock::now();
            run();
            time = std::chrono::duration_cast<std::chrono::microseconds>(Clock::now() - start).count();
        }
        std::sort(times.begin(), times.end());
        return times[2];
    };
    auto before = measure([&] { cv::resize(input, expected, size, 0, 0, cv::INTER_AREA); });
    auto after = measure([&] { quarterFrame(input, result); });
    if (cv::norm(expected, result, cv::NORM_INF) != 0)
        throw std::runtime_error("Unexpected full-frame output");
    std::printf("Synthetic RGBx, median us: reference=%ld optimized=%ld exact=1\n", before, after);
    auto start = Clock::now();
    Vision vision(models);
    std::printf("Model setup us=%ld\n", static_cast<long>(
        std::chrono::duration_cast<std::chrono::microseconds>(Clock::now() - start).count()));
    const cv::Mat face = (cv::Mat_<float>(1, 15) <<
        200, 120, 180, 210, 240, 180, 340, 180, 320, 240, 255, 280, 325, 280, 1);
    const auto native = nativeFace(face, -1);
    cv::Mat blank(height, width, CV_8UC3, cv::Scalar{});
    for (int threads : {1, 2, 3, 4}) {
        cv::setNumThreads(threads);
        auto detect = measure([&] { vision.detect(blank, false); });
        auto serial = measure([&] {
            std::optional<Embedding> tmp;
            vision.liveProbability(input, native);
            vision.sample(tmp, input, native, {});
        });
        auto parallel = measure([&] {
            std::optional<Embedding> tmp;
            vision.classify(tmp, input, native, -1, {}, true, true);
        });
        std::printf("Synthetic median us: threads=%d detect=%ld serial=%ld parallel=%ld\n",
                    threads, detect, serial, parallel);
    }
    std::fflush(stdout);
    if (!cv::ocl::haveOpenCL() || !cv::ocl::useOpenCL() ||
        !(cv::ocl::Device::getDefault().type() & cv::ocl::Device::TYPE_GPU)) {
        std::puts("OpenCL GPU unavailable");
        return;
    }
    const cv::ocl::ProgramSource src("uke", "quarter", R"CLC(
        __kernel void quarter(__global const uchar4 *src, int stride,
                              __global uchar4 *dst, int pitch) {
            int x = get_global_id(0), y = get_global_id(1);
            uint4 sum = (uint4)(0);
            for (int j=0;j<4;++j)
                for (int i=0;i<4;++i)
                    sum += convert_uint4(src[(4*y+j)*stride+4*x+i]);
            dst[y*pitch+x] = convert_uchar4((sum+7u+((sum>>4)&1u))>>4);
        }
    )CLC", "");
    cv::ocl::Kernel kernel("quarter", src);
    if (kernel.empty())
        throw std::runtime_error("OpenCL reduction kernel unavailable");
    cv::UMat in, out(size, CV_8UC4);
    const auto gpu = measure([&] {
        input.copyTo(in);
        size_t grid[] = {static_cast<size_t>(size.width), static_cast<size_t>(size.height)};
        kernel.args(cv::ocl::KernelArg::PtrReadOnly(in), static_cast<int>(in.step / 4),
                    cv::ocl::KernelArg::PtrWriteOnly(out), static_cast<int>(out.step / 4));
        if (!kernel.run_(2, grid, nullptr, true))
            throw std::runtime_error("OpenCL reduction failed");
        out.copyTo(result);
    });
    if (cv::norm(expected, result, cv::NORM_INF) != 0)
        throw std::runtime_error("OpenCL output mismatch");
    std::printf("Synthetic OpenCL including transfers, median us=%ld exact=1\n", gpu);
}

void checkModels(const std::filesystem::path &models)
{
    cv::setNumThreads(1);
    checkCapturePath();
    Vision vision(models);
    cv::Mat faces, frame(height, width, CV_8UC3, cv::Scalar{});
    vision.detector->detect(frame, faces);
    if (!faces.empty())
        throw std::runtime_error("Face detector accepted a blank fixture");
    {
        FaceExposure exposure;
        const Clock::time_point t{};
        cv::Mat dim(frame.size(), frame.type(), cv::Scalar::all(16));
        dim.colRange(width / 2, width).setTo(cv::Scalar::all(34));
        const auto light = LightMeter::read(dim);
        const auto raised = localizeLight(dim, light);
        ScreenFill fill;
        if (fill.update({100, 32, 0}, t, true) != -1 ||
            fill.update(light, t, false) != -1 ||
            fill.update(light, t + 85ms, false) != 1 ||
            fill.update(light, t + 500ms, false) != -1 ||
            fill.update(light, t + 505ms, false) != 2 ||
            fill.update({22, 24, 9}, t + 506ms, true) != 0 ||
            fill.update(light, t + 600ms, true) != -1 ||
            fill.update(light, t + 1500ms, true) != 1 ||
            fill.update(light, t + 2100ms, true) != -1)
            throw std::runtime_error("Screen light hysteresis changed");
        cv::Mat scene(frame.size(), frame.type(), cv::Scalar::all(100));
        scene(cv::Rect(10, 10, 140, 140)).setTo(cv::Scalar::all(20));
        cv::Mat subject = cv::Mat::zeros(1, 15, CV_32F);
        subject.at<float>(0) = subject.at<float>(1) = 10;
        subject.at<float>(2) = subject.at<float>(3) = 140;
        auto metered = subjectLight(scene, subject, {100, 20, 9});
        if (metered.median != 20 || metered.highlights != 9 ||
            !vision.locate(shadowSearch(frame), false).empty())
            throw std::runtime_error("Invalid subject metering or shadow detection");
        if (light.median != 16 || light.spread != 18 || light.highlights ||
            raised.at<cv::Vec3b>(0, 0)[0] <= 16 || dim.at<cv::Vec3b>(0, 0)[0] != 16 ||
            localizeLight(frame, LightMeter::read(frame)).data != frame.data ||
            exposure.meter(light, t) || exposure.meter(light, t + 70ms) ||
            exposure.meter(light, t + 80ms) != 1 || exposure.meter(light, t + 400ms) != 1 ||
            exposure.meter(light, t + 430ms) != 2 || exposure.meter(light, t + 1s) != 2 ||
            exposure.meter({30, 22, 10}, t + 1010ms) || exposure.meter(light, t + 1200ms) ||
            exposure.meter({80, 50, 0}, t + 1600ms))
            throw std::runtime_error("Invalid dim-scene metering or exposure hysteresis");
        const auto lut = dimCurve(10);
        if (lut.at<uchar>(0) || lut.at<uchar>(255) != 255 ||
            !std::is_sorted(lut.ptr<uchar>(), lut.ptr<uchar>() + 256))
            throw std::runtime_error("Invalid dim-scene tone curve");
        dim.setTo(cv::Scalar::all(118));
        if (localizeLight(dim, LightMeter::read(dim)).data != dim.data)
            throw std::runtime_error("Daylight localization changed");
    }
    cv::Mat features;
    vision.recognizer->feature(cv::Mat(112, 112, CV_8UC3, cv::Scalar{}), features);
    if (features.type() != CV_32F || features.total() != Embedding{}.size() || !cv::checkRange(features))
        throw std::runtime_error("Unexpected SFace model outputs");
    const cv::Mat bbox = (cv::Mat_<float>(1, 4) << 220, 130, 160, 190);
    cv::Mat detected = cv::Mat::zeros(1, 15, CV_32F);
    bbox.copyTo(detected.colRange(0, 4));
    if (framing(frame, detected) != Framing::checking)
        throw std::runtime_error("Centered face framing was rejected");
    detected.at<float>(0) = 96.0F;
    if (framing(frame, detected) != Framing::checking)
        throw std::runtime_error("Visible face near the old guide was rejected");
    cv::Mat pair;
    cv::vconcat(detected, detected, pair);
    if (framing(frame, pair) != Framing::multiple)
        throw std::runtime_error("Multiple faces were accepted");
    detected.at<float>(0) = 4.0F;
    if (framing(frame, detected) != Framing::checking)
        throw std::runtime_error("Visible face near the image edge was rejected");
    detected.at<float>(5) = -1.0F;
    if (framing(frame, detected) != Framing::center)
        throw std::runtime_error("Missing landmark was accepted");
    detected.at<float>(3) = 60.0F;
    if (framing(frame, detected) != Framing::closer || framing(frame, cv::Mat()) != Framing::searching)
        throw std::runtime_error("Face guidance classified an incomplete frame incorrectly");
    const cv::Mat landmarks = (cv::Mat_<float>(1, 15) <<
        200, 120, 180, 210, 240, 180, 340, 180, 320, 240, 255, 280, 325, 280, 1);
    // A landmark transported to each upright view must sample the same
    // physical pixel, even though the ISP output is slightly narrower than 4:3.
    for (int rotation : {-1, 0, 1, 2}) {
        auto view = landmarks.clone();
        auto &x = view.at<float>(4);
        auto &y = view.at<float>(5);
        if (rotation == cv::ROTATE_180 || rotation == cv::ROTATE_90_COUNTERCLOCKWISE)
            x = width - 1 - x;
        if (rotation == cv::ROTATE_180 || rotation == cv::ROTATE_90_CLOCKWISE)
            y = height - 1 - y;
        if (rotation == cv::ROTATE_90_CLOCKWISE || rotation == cv::ROTATE_90_COUNTERCLOCKWISE)
            std::swap(x, y);
        const auto mapped = nativeFace(view, rotation);
        if (std::abs(mapped.at<float>(4) - ((240.5F * captureWidth / width) - 0.5F)) > 0.01F
            || std::abs(mapped.at<float>(5) - ((180.5F * captureHeight / height) - 0.5F)) > 0.01F
            || mapped.at<float>(14) != 1.0F)
            throw std::runtime_error("Invalid native camera landmark mapping");
    }
    std::optional<Embedding> serial, parallel;
    vision.classify(serial, frame, landmarks, -1, {}, true, false);
    vision.classify(parallel, frame, landmarks, -1, {}, true, true);
    if (serial || parallel)
        throw std::runtime_error("Blank frame passed presentation checks");
    vision.classify(serial, frame, landmarks, -1, {}, false, false);
    vision.classify(parallel, frame, landmarks, -1, {}, false, true);
    if (!serial || !parallel || !matching(*serial, *parallel))
        throw std::runtime_error("Identity fixture changed");
    const auto tilted = pose(landmarks);
    if (!tilted || !readyForCapture(*tilted, false) || readyForCapture(*tilted, true))
        throw std::runtime_error("Passive alignment incorrectly requires a motion baseline");
    auto profile = landmarks.clone();
    profile.at<float>(8) = 345;
    auto turned = pose(profile);
    if (!turned || readyForCapture(*turned, false))
        throw std::runtime_error("Out-of-range nose was accepted");
    const auto end = Clock::time_point{};
    EnrollmentHints enrollment;
    if (enrollment.update(Framing::holdStill, end) != Framing::holdStill
        || enrollment.update(Framing::unclear, end + 50ms) != Framing::holdStill
        || enrollment.update(Framing::unclear, end + 500ms) != Framing::unclear
        || enrollment.update(Framing::multiple, end + 550ms) != Framing::multiple)
        throw std::runtime_error("Unstable enrollment instructions");
    PlacementHints hints(end);
    if (hints.due(Framing::dark, end) || hints.due(Framing::dark, end + 500ms)
        || !hints.due(Framing::dark, end + 1s) || hints.due(Framing::dark, end + 4s)
        || hints.due(Framing::closer, end + 5s) || !hints.due(Framing::closer, end + 6s)
        || hints.due(Framing::unclear, end + 9s) || hints.due(Framing::unclear, end + 10s)
        || placementPrompt(Framing::checking) || placementPrompt(Framing::blink))
        throw std::runtime_error("Invalid placement prompt cadence");
    cv::Mat backlit(frame.size(), frame.type(), cv::Scalar::all(200));
    backlit(cv::Rect(220, 130, 160, 190)).setTo(cv::Scalar::all(60));
    const auto curve = shadowCurve(backlit, bbox);
    if (curve.empty() || curve.at<uchar>(60) <= 60 || curve.at<uchar>(0) != 0 || curve.at<uchar>(255) != 255
        || !shadowCurve(frame, bbox).empty() || !vision.locate(frame, true).empty())
        throw std::runtime_error("Invalid backlight compensation or close face fallback");
    const auto probability = vision.liveProbability(frame, bbox);
    if (!std::isfinite(probability) || probability < 0 || probability >= liveThreshold)
        throw std::runtime_error("Invalid MiniFASNet probability");
    frame.setTo(cv::Scalar(40, 90, 150));
    if (std::abs(vision.liveProbability(frame, bbox) - 0.174F) > 0.04F)
        throw std::runtime_error("MiniFASNet BGR input range changed");
    const auto blankEyes = vision.aperture(frame, landmarks, *tilted);
    if (blankEyes.left || blankEyes.right)
        throw std::runtime_error("Blank frame produced eyelid landmarks");
    BlinkReference reference;
    const Aperture opened{0.24F, 0.28F}, closed{0.07F, 0.08F};
    if (reference.classify(closed) != Eyes::unknown || reference.classify(opened) != Eyes::open)
        throw std::runtime_error("Incorrect blink initialization");
    reference.remember(opened);
    if (reference.classify(closed) != Eyes::closed || reference.classify({0.24F, 0.08F}) != Eyes::unknown
        || reference.classify({}) != Eyes::unknown || reference.classify({0.20F, 0.23F}) != Eyes::open)
        throw std::runtime_error("Invalid bilateral eyelid motion");

    Motion shortBlink;
    shortBlink.advance(reference.classify(opened), 0.0F, end);
    shortBlink.advance(reference.classify({0.20F, 0.07F}), 0.0F, end + 40ms);
    shortBlink.advance(reference.classify(opened), 0.0F, end + 80ms);
    if (shortBlink.finished())
        throw std::runtime_error("A unilateral wink completed the challenge");
    shortBlink.advance(reference.classify(closed), 0.0F, end + 120ms);
    shortBlink.advance(reference.classify(opened), 0.0F, end + 160ms);
    if (!shortBlink.finished())
        throw std::runtime_error("A short bilateral blink was missed");

    for (const bool left : {false, true}) {
        const Framing requested = left ? Framing::turnLeft : Framing::turnRight;
        const float turned = left ? 0.27F : -0.27F;
        const auto start = Clock::time_point{};
        Motion motion(left);
        motion.advance(Eyes::closed, 0.0F, start);
        motion.advance(Eyes::open, 0.0F, start + 100ms);
        motion.advance(Eyes::unknown, 0.0F, start + 200ms);
        motion.advance(Eyes::open, 0.0F, start + 300ms);
        if (motion.prompt() != Framing::blink || motion.completed() != 0)
            throw std::runtime_error("Blink accepted without a bilateral close after open");
        motion.advance(Eyes::closed, 0.0F, start + 400ms);
        motion.advance(Eyes::open, 0.0F, start + 3s);
        if (motion.prompt() != Framing::blink)
            throw std::runtime_error("Blink accepted after the eyes stayed closed");
        motion.advance(Eyes::closed, 0.0F, start + 3100ms);
        motion.advance(Eyes::open, 0.0F, start + 3200ms);
        if (motion.prompt() != requested || motion.completed() != 1)
            throw std::runtime_error("Blink did not advance to the requested turn");
        motion.advance(Eyes::open, -turned, start + 3300ms);
        motion.advance(Eyes::open, -turned, start + 3400ms);
        if (motion.prompt() != requested)
            throw std::runtime_error("Wrong direction accepted");
        motion.advance(Eyes::open, turned, start + 3500ms);
        motion.advance(Eyes::open, turned, start + 3600ms);
        if (motion.prompt() != Framing::lookForward || motion.finished())
            throw std::runtime_error("Turn did not require a return to the forward pose");
        motion.advance(Eyes::open, 0.0F, start + 3700ms);
        motion.advance(Eyes::open, 0.0F, start + 3800ms);
        if (!motion.finished())
            throw std::runtime_error("Requested motion was not accepted");
    }
    const auto start = Clock::time_point{};
    Motion blink;
    blink.advance(Eyes::closed, 0.0F, start);
    blink.advance(Eyes::open, 0.0F, start + 100ms);
    blink.advance(Eyes::unknown, 0.0F, start + 133ms);
    if (blink.finished())
        throw std::runtime_error("Unlock blink accepted without a verified close");
    blink.advance(Eyes::closed, 0.0F, start + 166ms);
    blink.advance(Eyes::open, 0.0F, start + 199ms);
    if (!blink.finished() || !blink.forward(0.0F) || blink.forward(0.2F))
        throw std::runtime_error("Short unlock blink did not require a frontal return");
    if (!vision.detect(frame, true).empty())
        throw std::runtime_error("Reduced detector accepted a blank fixture");
    Template sample{};
    for (auto &embedding : sample)
        embedding.front() = 1.0F;
    if (!valid(sample))
        throw std::runtime_error("Matching fixture was rejected");
    Template sequence{};
    Captures captures;
    if (!matchesSequence(sample.front(), &sample, sequence, 0)
        || captures.add(sequence, sample.front(), 0)
        || captures.add(sequence, sample.front(), 50 * GST_MSECOND) || captures.count != 1
        || captures.add(sequence, sample.front(), 100 * GST_MSECOND)
        || !captures.add(sequence, sample.front(), 200 * GST_MSECOND) || !valid(sequence))
        throw std::runtime_error("Face capture spacing or sample count is invalid");
    sample.back().front() = 0.0F;
    sample.back().back() = 1.0F;
    if (valid(sample) || matchesSequence(sample.back(), &sample, sequence, 0)
        || matchesSequence(sample.back(), nullptr, sequence, 2))
        throw std::runtime_error("Mismatched fixture was accepted");
}

Result observe(const std::filesystem::path &models, Template &samples, const Template *stored, int connection,
               Operation operation, bool requireMotion, bool allowFill)
{
    const bool locking = verification(operation);
    const bool quality = qualityPreview(operation);
    const bool guided = quality || operation == Operation::enrollGuided || operation == Operation::enrollChallenge;
    const bool checkPose = locking || quality || operation == Operation::enrollChallenge;
    const bool challenge = requireMotion && checkPose;
    // Feed SFace and the presentation model the same ISP output and
    // resampling at enrollment and unlock, including on the CPU debayer.
    constexpr int streamWidth = captureWidth;
    constexpr int streamHeight = captureHeight;
    CaptureTiming timing(locking);
    const auto cores = std::thread::hardware_concurrency();
    const bool concurrent = locking && cores >= 4;
    cv::setNumThreads(cores && cores < 4 ? 1 : 2);
    // Load only public weights in parallel with GStreamer initialization.
    // The worker and all its model state die with this single request.
    auto prepare = std::async(concurrent ? std::launch::async : std::launch::deferred,
                              [&models, challenge, concurrent] {
        Vision loaded(models, challenge);
        if (concurrent) {
            // Allocate the first-pass networks during camera startup. Never
            // feed these synthetic outputs into the capture state machine.
            loaded.detect(cv::Mat::zeros(height, width, CV_8UC3), false);
            cv::Mat discarded;
            loaded.recognizer->feature(cv::Mat::zeros(112, 112, CV_8UC3), discarded);
        }
        return loaded;
    });
    gst_init(nullptr, nullptr);
    // Request the fitted front camera and keep only its latest frame.
    // Keep native RGBx until after each crop to avoid full-frame color conversion.
    FaceExposure exposure; // Outlives the pipeline and its streaming callback.
    const std::string description = std::string("libcamerasrc name=face_sensor camera-name=") + camera
        + " ! video/x-raw,format=RGBx,width=" + std::to_string(streamWidth) + ",height=" + std::to_string(streamHeight)
        + ",framerate=30/1 ! appsink name=capture max-buffers=1 drop=true sync=false enable-last-sample=false";
    GError *failure = nullptr;
    std::unique_ptr<GstElement, StopPipeline> pipeline(gst_parse_launch(description.c_str(), &failure));
    if (failure) {
        g_error_free(failure);
        return Result::unavailable;
    }
    if (!pipeline || !GST_IS_BIN(pipeline.get()))
        return Result::unavailable;
    exposure.attach(pipeline.get());
    std::unique_ptr<GstElement, decltype(&gst_object_unref)> sink(
        gst_bin_get_by_name(GST_BIN(pipeline.get()), "capture"), gst_object_unref);
    if (!sink || gst_element_set_state(pipeline.get(), GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE)
        return Result::unavailable;

    const auto start = Clock::now();
    PlacementHints hints(start);
    EnrollmentHints enrollment;
    auto next = start + 250ms; // Let the stock ISP start exposure and colour adjustment.
    ScreenFill fill;
    bool lowLux = false;
    allowFill = allowFill && operation == Operation::verifyGuided;
    auto orientation = locking ? displayHint(allowFill ? &lowLux : nullptr) : std::size_t{0};
    auto vision = prepare.get();
    timing.ready = timing.elapsed();
    constexpr std::array<int, 4> rotations{cv::ROTATE_180, -1, cv::ROTATE_90_CLOCKWISE, cv::ROTATE_90_COUNTERCLOCKWISE};

    int previewRotation = rotations[orientation];
    bool aligned = false;
    bool close = false;
    unsigned misses = 0;
    Captures captures;
    auto &accepted = captures.count;
    std::optional<Motion> motion;
    BlinkReference reference;
    auto lastMatchedEyes = Eyes::unknown;
    auto lastMatched = start;
    auto lastFraming = Framing::searching;
    std::size_t progress = 0;
    bool seen = false;
    GstClockTime lastTimestamp = GST_CLOCK_TIME_NONE;
    const auto deadline = start + (guided ? 28s : locking ? 17s : collectionTime);
    cv::Mat reduced, rgba, frame, upright, corrected;
    while (Clock::now() < deadline && requestPending(connection)) {
        std::unique_ptr<GstSample, decltype(&gst_sample_unref)> sample(
            gst_app_sink_try_pull_sample(GST_APP_SINK(sink.get()), 225 * GST_MSECOND), gst_sample_unref);
        if (!sample) {
            if (gst_app_sink_is_eos(GST_APP_SINK(sink.get())))
                return Result::unavailable;
            continue;
        }
        GstVideoInfo info{};
        auto *caps = gst_sample_get_caps(sample.get());
        auto *buffer = gst_sample_get_buffer(sample.get());
        MappedFrame map;
        if (!caps || !buffer || !gst_video_info_from_caps(&info, caps)
            || info.width != streamWidth || info.height != streamHeight || GST_VIDEO_INFO_FORMAT(&info) != GST_VIDEO_FORMAT_RGBx
            || !(map.mapped = gst_video_frame_map(&map.frame, &info, buffer, GST_MAP_READ)))
            return Result::unavailable;
        const auto timestamp = GST_BUFFER_PTS(buffer);
        if (!GST_CLOCK_TIME_IS_VALID(timestamp)
            || (GST_CLOCK_TIME_IS_VALID(lastTimestamp) && timestamp <= lastTimestamp))
            return Result::unavailable;
        lastTimestamp = timestamp;
        if (!seen)
            timing.first = timing.elapsed();
        seen = true;
        const cv::Mat captured(streamHeight, streamWidth, CV_8UC4, GST_VIDEO_FRAME_PLANE_DATA(&map.frame, 0),
                               GST_VIDEO_FRAME_PLANE_STRIDE(&map.frame, 0));
        if (!guided && !allowFill && Clock::now() < next)
            continue;
        // Use a small copy only for localization, eye motion and the UI.
        quarterFrame(captured, reduced);
        cv::resize(reduced, rgba, {width, height});
        cv::cvtColor(rgba, frame, cv::COLOR_RGBA2BGR);
        const auto meter = LightMeter::read(frame);
        if (Clock::now() < next) {
            if (allowFill && !aligned) {
                exposure.meter(meter, Clock::now());
                fill.notify(connection, meter, Clock::now(), lowLux);
            } else if (guided) {
                exposure.meter(meter, Clock::now());
            }
        }
        const auto visible = localizeLight(frame, meter);
        if (Clock::now() < next) {
            if (guided)
                preview(connection, visible, previewRotation, lastFraming, progress, quality);
            continue;
        }
        const int rotation = rotations[orientation];
        if (rotation >= 0)
            cv::rotate(frame, upright, rotation);
        const auto &image = rotation >= 0 ? upright : frame;
        // During a blink, run localization more frequently at half size.
        const bool checkingBlink = motion && !motion->finished() && motion->prompt() == Framing::blink;
        const auto measurementStart = Clock::now();
        // Only localization and preview use the scene correction. Compute the
        // single classifier curve below from the original face pixels.
        cv::Mat located;
        if (visible.data == frame.data)
            located = image;
        else if (rotation >= 0) {
            cv::rotate(visible, corrected, rotation);
            located = corrected;
        } else
            located = visible;
        const bool fast = checkingBlink || (aligned && close);
        auto faces = vision.locate(located, fast);
        if (visible.data != frame.data && faces.rows == 1) {
            // Never suppress a competing detection in the unmodified scene.
            auto original = vision.locate(image, fast);
            if (original.rows > 1)
                faces = original;
        }
        if (faces.empty() && meter.median < 46 && meter.median >= 6 && meter.spread >= 6 && !checkingBlink) {
            // Never replace a detection (including a competing face) with
            // the enhanced search. Do not retry an identity or PAD failure.
            if (visible.data != frame.data)
                faces = vision.locate(image, fast);
            if (faces.empty())
                faces = vision.locate(shadowSearch(located), fast);
        }
        const auto measured = subjectLight(image, faces, meter);
        exposure.meter(measured, Clock::now());
        if (allowFill)
            fill.notify(connection, measured, Clock::now(), lowLux);
        auto state = framing(image, faces);
        const auto head = checkPose && state == Framing::checking ? pose(faces.row(0)) : std::nullopt;
        const auto curve = state == Framing::checking ? shadowCurve(image, faces) : cv::Mat{};
        auto eyes = Eyes::unknown;
        Aperture lids;
        if (checkingBlink && head) {
            // Inspect eye state on each usable frame. Full identity checks
            // still gate every eye transition and run regularly between them.
            lids = vision.aperture(image, faces.row(0), *head, curve);
            eyes = reference.classify(lids);
            const bool changed = eyes != Eyes::unknown && eyes != lastMatchedEyes;
            if (!changed && Clock::now() - lastMatched < blinkIdentitySpacing) {
                if (guided)
                    preview(connection, visible, rotation, lastFraming, progress, quality);
                continue;
            }
        }
        const bool inPosition = !checkPose || (head && (motion
            ? !motion->finished() || motion->forward(head->yaw) : readyForCapture(*head, challenge)));
        const bool requirePassive = !motion || motion->finished();
        const bool inGuide = state == Framing::checking;
        const bool singleFace = faces.rows == 1 && faces.cols == 15 && cv::checkRange(faces);
        std::optional<Embedding> embedding;
        struct ClearSample {
            std::optional<Embedding> &value;
            ~ClearSample() { if (value) explicit_bzero(value->data(), sizeof(Embedding)); }
        } clearSample{embedding};
        if (inGuide && singleFace && inPosition) {
            const auto native = nativeFace(faces, rotation);
            if (timing.locate < 0)
                timing.locate = timing.elapsed();
            vision.classify(embedding, captured, native, rotation, curve, requirePassive, concurrent);
        }
        if (quality || (operation == Operation::verifyGuided && !motion)) {
            if ((state == Framing::searching || (inGuide && !embedding)) && dark(image, faces))
                state = Framing::dark;
            else if (inGuide && !inPosition)
                state = Framing::lookStraight;
            else if (inGuide && !embedding)
                state = Framing::unclear;
        }
        // Hold orientation as soon as a face is located, even while exposure
        // settles. Resume probing after a sustained loss or a tablet rotation.
        if (singleFace) {
            close = std::max(faces.at<float>(2), faces.at<float>(3)) >= 345;
            previewRotation = rotation;
            aligned = true;
            misses = 0;
        } else if (!motion && (!aligned || ++misses >= 4)) {
            aligned = false;
            orientation = (orientation + 1) % rotations.size();
        }
        const auto now = Clock::now();
        if (now >= deadline)
            break;
        const bool multipleFaces = faces.rows > 1;
        const bool expiredMatch = now - lastMatched > motionFrameGap;
        if (locking && !motion && expiredMatch && accepted < samples.size())
            accepted = 0;
        const bool match = embedding && matchesSequence(*embedding, stored, samples, accepted);
        if (motion && (multipleFaces || expiredMatch || (embedding && !match))) {
            if (locking)
                return Result::denied;
            // Restart the whole challenge. Reuse captured samples only if a
            // single face passes the frontal liveness and identity checks again.
            if (multipleFaces)
                accepted = 0;
            motion.reset();
        } else if (match) {
            lastMatched = now;
            if (motion) {
                // Completion must also pass the original passive model on a
                // subsequent frontal frame of the same identity.
                if (motion->finished())
                    return stored ? Result::verified : Result::enrolled;
                if (checkingBlink && eyes == Eyes::open)
                    reference.remember(lids);
                if (eyes != Eyes::unknown)
                    lastMatchedEyes = eyes;
                motion->advance(eyes, head->yaw, now);
                state = motion->finished() ? Framing::finishing : motion->prompt();
            } else {
                const bool complete = captures.add(samples, *embedding, timestamp);
                state = Framing::holdStill;
                if (complete && timing.sequence < 0)
                    timing.sequence = timing.elapsed();
                if (complete && !challenge)
                    return stored ? Result::verified : Result::enrolled;
                if (complete) {
                    reference = {};
                    lids = vision.aperture(image, faces.row(0), *head, curve);
                    lastMatchedEyes = reference.classify(lids);
                    reference.remember(lids);
                    if (locking) {
                        motion.emplace();
                        if (!showPrompt(connection, Framing::blink))
                            return Result::unavailable;
                    } else {
                        unsigned char random{};
                        if (getrandom(&random, sizeof(random), 0) != sizeof(random))
                            return Result::unavailable;
                        motion.emplace((random & 1) != 0);
                    }
                    motion->advance(lastMatchedEyes, head->yaw, now);
                    state = motion->prompt();
                }
            }
        } else if (!motion && (multipleFaces || (locking && embedding))) {
            accepted = 0;
        } else if (!motion && embedding && quality) {
            // Enrollment keeps only the first subject's verified samples for
            // this request. Every subsequent capture must match all of them.
            state = Framing::unclear;
        }
        if (guided) {
            if (!aligned && state != Framing::dark && state != Framing::multiple)
                state = Framing::searching;
            const auto movements = motion ? std::min(motion->completed(), 1U) : 0U;
            lastFraming = enrollment.update(state, now);
            progress = accepted + movements;
            preview(connection, visible, previewRotation, lastFraming, progress, quality);
        }
        if (operation == Operation::verifyGuided && !motion && hints.due(state, now)
            && !showPrompt(connection, state))
            return Result::unavailable;
        // With a challenge, read new frames promptly enough to observe a blink.
        if (!motion && match)
            next = measurementStart + captureSpacing;
    }
    return seen ? Result::noFace : Result::unavailable;
}

}
