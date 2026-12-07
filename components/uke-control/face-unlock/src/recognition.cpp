// SPDX-License-Identifier: MIT
#include "recognition.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <span>
#include <stdexcept>
#include <memory>
#include <numeric>
#include <string>
#include <opencv2/dnn.hpp>
#include <opencv2/imgproc.hpp>
#include <opencv2/objdetect/face.hpp>
#include <sys/socket.h>
#include <gst/app/gstappsink.h>
#include <gst/video/video.h>

namespace uke::face {
namespace {

using Clock = std::chrono::steady_clock;
using namespace std::chrono_literals;
constexpr int width = 640;
constexpr int height = 480;
constexpr char camera[] = "/base/soc/qcom,qupv3_1_geni_se@8c0000/i2c@880000/camera@10";
constexpr double matchThreshold = 0.55;
constexpr float liveThreshold = 0.90F;
constexpr auto collectionTime = 7s;

struct Vision {
    explicit Vision(const std::filesystem::path &models)
        : detector(cv::FaceDetectorYN::create((models / "yunet.onnx").string(), "", {width, height}, 0.90F)),
          recognizer(cv::FaceRecognizerSF::create((models / "sface.onnx").string(), "")),
          liveness(cv::dnn::readNetFromONNX((models / "liveness.onnx").string()))
    {
    }

    float liveProbability(const cv::Mat &frame, const cv::Mat &face)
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
        liveness.setInput(cv::dnn::blobFromImage(crop, 1.0 / 255.0, {80, 80}));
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

    cv::Mat detect(const cv::Mat &frame)
    {
        cv::Mat faces;
        detector->setInputSize(frame.size());
        detector->detect(frame, faces);
        return faces;
    }

    std::optional<Embedding> sample(const cv::Mat &frame, const cv::Mat &faces)
    {
        if (faces.rows != 1 || faces.cols != 15 || !cv::checkRange(faces))
            return {};
        const auto face = faces.row(0);
        const auto w = face.at<float>(2);
        const auto h = face.at<float>(3);
        if (w < 90 || h < 90 || w > frame.cols || h > frame.rows || liveProbability(frame, face) < liveThreshold)
            return {};
        cv::Mat crop, features;
        recognizer->alignCrop(frame, face, crop);
        recognizer->feature(crop, features);
        if (features.total() != Embedding{}.size() || features.type() != CV_32F
            || !features.isContinuous() || !cv::checkRange(features) || cv::norm(features) <= 0)
            return {};
        Embedding result{};
        cv::normalize(features, features);
        std::copy_n(features.ptr<float>(), result.size(), result.begin());
        return result;
    }

    cv::Ptr<cv::FaceDetectorYN> detector;
    cv::Ptr<cv::FaceRecognizerSF> recognizer;
    cv::dnn::Net liveness;
};

Framing framing(const cv::Mat &frame, const cv::Mat &faces)
{
    if (faces.rows > 1)
        return Framing::multiple;
    if (faces.rows != 1 || faces.cols != 15 || !cv::checkRange(faces))
        return Framing::searching;
    const auto face = faces.row(0);
    const auto x = face.at<float>(0) / frame.cols;
    const auto y = face.at<float>(1) / frame.rows;
    const auto w = face.at<float>(2);
    const auto h = face.at<float>(3);
    if (w < 90 || h < 90)
        return Framing::closer;
    // Ends of the same centered guide drawn by the Qt preview.
    if (x < 0.22F || y < 0.12F || x + w / frame.cols > 0.78F || y + h / frame.rows > 0.88F)
        return Framing::center;
    return Framing::checking;
}

void preview(int connection, const cv::Mat &frame, Framing state, std::size_t accepted)
{
    const bool portrait = frame.cols < frame.rows;
    Preview header{.width = portrait ? previewShort : previewLong, .height = portrait ? previewLong : previewShort,
                         .framing = state, .accepted = static_cast<std::uint32_t>(accepted)};
    cv::Mat small;
    cv::resize(frame, small, {static_cast<int>(header.width), static_cast<int>(header.height)}, 0, 0, cv::INTER_AREA);
    cv::flip(small, small, 1);
    iovec slices[]{
        {&header, sizeof(header)},
        {small.data, previewBytes},
    };
    msghdr message{};
    message.msg_iov = slices;
    message.msg_iovlen = std::size(slices);
    // A blocked preview consumer must never affect camera or authentication timing.
    sendmsg(connection, &message, MSG_NOSIGNAL | MSG_DONTWAIT);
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

void checkModels(const std::filesystem::path &models)
{
    cv::setNumThreads(1);
    Vision vision(models);
    cv::Mat faces, frame(height, width, CV_8UC3, cv::Scalar{});
    vision.detector->detect(frame, faces);
    if (!faces.empty())
        throw std::runtime_error("Face detector accepted a blank fixture");
    cv::Mat features;
    vision.recognizer->feature(cv::Mat(112, 112, CV_8UC3, cv::Scalar{}), features);
    if (features.type() != CV_32F || features.total() != Embedding{}.size() || !cv::checkRange(features))
        throw std::runtime_error("Unexpected SFace model outputs");
    const cv::Mat bbox = (cv::Mat_<float>(1, 4) << 220, 130, 160, 190);
    cv::Mat detected = cv::Mat::zeros(1, 15, CV_32F);
    bbox.copyTo(detected.colRange(0, 4));
    if (framing(frame, detected) != Framing::checking)
        throw std::runtime_error("Centered face framing was rejected");
    detected.at<float>(0) = 4.0F;
    if (framing(frame, detected) != Framing::center)
        throw std::runtime_error("Off-center face framing was accepted");
    detected.at<float>(3) = 60.0F;
    if (framing(frame, detected) != Framing::closer || framing(frame, cv::Mat()) != Framing::searching)
        throw std::runtime_error("Face guidance classified an incomplete frame incorrectly");
    const auto probability = vision.liveProbability(frame, bbox);
    if (!std::isfinite(probability) || probability < 0 || probability >= liveThreshold)
        throw std::runtime_error("Invalid MiniFASNet probability");
    Template sample{};
    for (auto &embedding : sample)
        embedding.front() = 1.0F;
    if (!valid(sample))
        throw std::runtime_error("Matching fixture was rejected");
    sample.back().front() = 0.0F;
    sample.back().back() = 1.0F;
    if (valid(sample))
        throw std::runtime_error("Mismatched fixture was accepted");
}

Result observe(const std::filesystem::path &models, Template &samples, const Template *stored, int connection, bool guided)
{
    cv::setNumThreads(2);
    Vision vision(models);
    gst_init(nullptr, nullptr);
    // Discard queued frames; admission is tied to the built-in sensor by libcamera ID.
    const std::string description = std::string("libcamerasrc camera-name=") + camera
        + " ! video/x-raw,width=640,height=480 ! videoconvert"
          " ! video/x-raw,format=BGR ! appsink name=capture max-buffers=1 drop=true sync=false";
    GError *failure = nullptr;
    std::unique_ptr<GstElement, StopPipeline> pipeline(gst_parse_launch(description.c_str(), &failure));
    if (failure) {
        g_error_free(failure);
        return Result::unavailable;
    }
    if (!pipeline || !GST_IS_BIN(pipeline.get()))
        return Result::unavailable;
    std::unique_ptr<GstElement, decltype(&gst_object_unref)> sink(
        gst_bin_get_by_name(GST_BIN(pipeline.get()), "capture"), gst_object_unref);
    if (!sink || gst_element_set_state(pipeline.get(), GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE)
        return Result::unavailable;

    const auto start = Clock::now();
    auto next = start + 400ms; // Let the stock ISP start exposure and colour adjustment.
    constexpr std::array<int, 4> rotations{cv::ROTATE_180, -1, cv::ROTATE_90_CLOCKWISE, cv::ROTATE_90_COUNTERCLOCKWISE};
    std::size_t orientation = 0;
    bool aligned = false;
    std::size_t accepted = 0;
    bool seen = false;
    GstClockTime lastTimestamp = GST_CLOCK_TIME_NONE;
    const auto deadline = start + (guided ? 25s : collectionTime);
    while (Clock::now() < deadline && requestPending(connection)) {
        std::unique_ptr<GstSample, decltype(&gst_sample_unref)> sample(
            gst_app_sink_try_pull_sample(GST_APP_SINK(sink.get()), 225 * GST_MSECOND), gst_sample_unref);
        if (!sample) {
            if (gst_app_sink_is_eos(GST_APP_SINK(sink.get())))
                return Result::unavailable;
            continue;
        }
        if (Clock::now() < next)
            continue;
        GstVideoInfo info{};
        auto *caps = gst_sample_get_caps(sample.get());
        auto *buffer = gst_sample_get_buffer(sample.get());
        MappedFrame map;
        if (!caps || !buffer || !gst_video_info_from_caps(&info, caps)
            || info.width != width || info.height != height || GST_VIDEO_INFO_FORMAT(&info) != GST_VIDEO_FORMAT_BGR
            || !(map.mapped = gst_video_frame_map(&map.frame, &info, buffer, GST_MAP_READ)))
            return Result::unavailable;
        const auto timestamp = GST_BUFFER_PTS(buffer);
        if (!GST_CLOCK_TIME_IS_VALID(timestamp)
            || (GST_CLOCK_TIME_IS_VALID(lastTimestamp) && timestamp <= lastTimestamp))
            return Result::unavailable;
        lastTimestamp = timestamp;
        seen = true;
        const cv::Mat frame(height, width, CV_8UC3, GST_VIDEO_FRAME_PLANE_DATA(&map.frame, 0),
                            GST_VIDEO_FRAME_PLANE_STRIDE(&map.frame, 0));
        cv::Mat upright;
        const int rotation = rotations[orientation];
        if (rotation >= 0)
            cv::rotate(frame, upright, rotation);
        const auto &image = rotation >= 0 ? upright : frame;
        const auto faces = vision.detect(image);
        auto state = guided ? framing(image, faces) : Framing::checking;
        const auto embedding = state == Framing::checking ? vision.sample(image, faces) : std::nullopt;
        if (!aligned) {
            // For setup, a detected face establishes orientation even before it
            // fits the guide or passes liveness. The preview does not spin while probing.
            if (guided ? faces.rows == 1 && faces.cols == 15 && cv::checkRange(faces) : embedding.has_value())
                aligned = true;
            else
                orientation = (orientation + 1) % rotations.size();
        }
        const bool match = embedding && (stored
            ? std::ranges::count_if(*stored, [&](const auto &reference) { return matching(reference, *embedding); }) >= 2
            : std::ranges::all_of(std::span(samples.data(), accepted),
                                  [&](const auto &earlier) { return matching(earlier, *embedding); }));
        if (match) {
            samples[accepted++] = *embedding;
            state = Framing::holdStill;
        } else {
            accepted = 0;
        }
        if (guided) {
            cv::Mat waiting;
            if (!aligned) {
                cv::rotate(frame, waiting, rotations.front());
                state = Framing::searching;
            }
            preview(connection, aligned ? image : waiting, state, accepted);
        }
        if (accepted == samples.size())
            return stored ? Result::verified : Result::enrolled;
        if (match || guided)
            next = Clock::now() + 230ms;
    }
    return seen ? Result::noFace : Result::unavailable;
}

}
