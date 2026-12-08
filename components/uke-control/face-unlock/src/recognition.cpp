// SPDX-License-Identifier: MIT
#include "recognition.hpp"
#include "liveness.hpp"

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
constexpr int captureWidth = 960;
constexpr int captureHeight = 720;
constexpr char camera[] = "/base/soc/qcom,qupv3_1_geni_se@8c0000/i2c@880000/camera@10";
constexpr double matchThreshold = 0.55;
constexpr float liveThreshold = 0.90F;
constexpr auto collectionTime = 7s;
constexpr auto motionFrameGap = 1s;
constexpr auto captureSpacing = 100ms;

struct FacePose {
    cv::Point2f left, right, horizontal;
    float distance;
    float yaw;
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
    return FacePose{left, right, horizontal, distance, (point(8) - midline).dot(horizontal) / distance};
}

struct Vision {
    explicit Vision(const std::filesystem::path &models)
        : detector(cv::FaceDetectorYN::create((models / "yunet.onnx").string(), "", {width, height}, 0.90F)),
          recognizer(cv::FaceRecognizerSF::create((models / "sface.onnx").string(), "")),
          liveness(cv::dnn::readNetFromONNX((models / "liveness.onnx").string())),
          eyeState(cv::dnn::readNetFromONNX((models / "eyes.onnx").string()))
    {
    }

    float openProbability(const cv::Mat &image)
    {
        eyeState.setInput(cv::dnn::blobFromImage(image, 1.0 / 255.0, {32, 32}, {127, 127, 127}));
        const auto scores = eyeState.forward();
        if (scores.type() != CV_32F || scores.total() != 2 || !cv::checkRange(scores, true, nullptr, 0, 1.001))
            throw std::runtime_error("Unexpected Open Model Zoo eye state output");
        const auto *probability = scores.ptr<float>();
        if (std::abs(probability[0] + probability[1] - 1.0F) > 0.001F)
            throw std::runtime_error("Invalid eye state probabilities");
        return probability[0];
    }

    Eyes eyes(const cv::Mat &frame, const FacePose &pose)
    {
        const auto cropOpen = [&](const cv::Point2f &center) {
            // Use the two YuNet eye centres to estimate the eye region's
            // size and roll. A separate square goes into the model per eye.
            constexpr int side = 32;
            const auto x = pose.horizontal * (pose.distance * 0.78F / side);
            const cv::Point2f y(-x.y, x.x);
            const auto corner = center - (x + y) * ((side - 1) / 2.0F);
            const cv::Matx23f toFrame(x.x, y.x, corner.x, x.y, y.y, corner.y);
            cv::Mat crop;
            cv::warpAffine(frame, crop, toFrame, {side, side}, cv::INTER_LINEAR | cv::WARP_INVERSE_MAP,
                           cv::BORDER_REPLICATE);
            return openProbability(crop);
        };
        const auto left = cropOpen(pose.left);
        const auto right = cropOpen(pose.right);
        if (left >= 0.75F && right >= 0.75F)
            return Eyes::open;
        if (left <= 0.25F && right <= 0.25F)
            return Eyes::closed;
        return Eyes::unknown;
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
        // The original MiniFASNet numpy ToTensor keeps BGR values in [0, 255].
        // This ONNX export contains the original weights and expects that range.
        liveness.setInput(cv::dnn::blobFromImage(crop, 1.0, {80, 80}));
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
        if (w < 90 || h < 90 || w > frame.cols || h > frame.rows)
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
    cv::dnn::Net eyeState;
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
    frame.setTo(cv::Scalar(40, 90, 150));
    if (std::abs(vision.liveProbability(frame, bbox) - 0.174F) > 0.04F)
        throw std::runtime_error("MiniFASNet BGR input range changed");
    vision.openProbability(frame);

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

Result observe(const std::filesystem::path &models, Template &samples, const Template *stored, int connection,
               Operation operation)
{
    const bool locking = operation == Operation::verifyChallenge;
    const bool quality = operation == Operation::enrollQuality;
    const bool guided = quality || operation == Operation::enrollGuided || operation == Operation::enrollChallenge;
    const bool challenge = locking || quality || operation == Operation::enrollChallenge;
    cv::setNumThreads(2);
    gst_init(nullptr, nullptr);
    // Discard queued frames; admission is tied to the built-in sensor by libcamera ID.
    const std::string description = std::string("libcamerasrc camera-name=") + camera
        + " ! video/x-raw,width=" + std::to_string(captureWidth) + ",height=" + std::to_string(captureHeight)
        + ",framerate=30/1 ! videoconvert"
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
    Vision vision(models);
    constexpr std::array<int, 4> rotations{cv::ROTATE_180, -1, cv::ROTATE_90_CLOCKWISE, cv::ROTATE_90_COUNTERCLOCKWISE};
    std::size_t orientation = 0;
    bool aligned = false;
    std::size_t accepted = 0;
    std::optional<Motion> motion;
    auto lastMatched = start;
    auto lastPrompt = Framing::searching;
    auto lastFraming = Framing::searching;
    std::size_t progress = 0;
    bool seen = false;
    GstClockTime lastTimestamp = GST_CLOCK_TIME_NONE;
    const auto deadline = start + (guided ? 28s : locking ? 17s : collectionTime);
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
            || info.width != captureWidth || info.height != captureHeight || GST_VIDEO_INFO_FORMAT(&info) != GST_VIDEO_FORMAT_BGR
            || !(map.mapped = gst_video_frame_map(&map.frame, &info, buffer, GST_MAP_READ)))
            return Result::unavailable;
        const auto timestamp = GST_BUFFER_PTS(buffer);
        if (!GST_CLOCK_TIME_IS_VALID(timestamp)
            || (GST_CLOCK_TIME_IS_VALID(lastTimestamp) && timestamp <= lastTimestamp))
            return Result::unavailable;
        lastTimestamp = timestamp;
        seen = true;
        const cv::Mat captured(captureHeight, captureWidth, CV_8UC3, GST_VIDEO_FRAME_PLANE_DATA(&map.frame, 0),
                               GST_VIDEO_FRAME_PLANE_STRIDE(&map.frame, 0));
        if (Clock::now() < next) {
            if (guided)
                preview(connection, captured, aligned ? rotations[orientation] : rotations.front(), lastFraming,
                        progress, quality);
            continue;
        }
        cv::Mat frame;
        cv::resize(captured, frame, {width, height}, 0, 0, cv::INTER_AREA);
        cv::Mat upright;
        const int rotation = rotations[orientation];
        if (rotation >= 0)
            cv::rotate(frame, upright, rotation);
        const auto &image = rotation >= 0 ? upright : frame;
        const auto faces = vision.detect(image);
        auto state = guided || locking ? framing(image, faces) : Framing::checking;
        const auto head = challenge && state == Framing::checking ? pose(faces.row(0)) : std::nullopt;
        const bool inPosition = !challenge || (head && (motion
            ? !motion->finished() || motion->forward(head->yaw) : std::abs(head->yaw) <= 0.18F));
        const bool requirePassive = !motion || motion->finished();
        const bool inGuide = state == Framing::checking;
        const bool singleFace = faces.rows == 1 && faces.cols == 15 && cv::checkRange(faces);
        const bool live = inGuide && singleFace && inPosition
            && (!requirePassive || vision.liveProbability(image, faces.row(0)) >= liveThreshold);
        const auto embedding = live ? vision.sample(image, faces) : std::nullopt;
        if (quality) {
            if ((state == Framing::searching || (inGuide && !embedding)) && dark(image, faces))
                state = Framing::dark;
            else if (inGuide && !inPosition)
                state = Framing::lookStraight;
            else if (inGuide && !embedding)
                state = Framing::unclear;
        }
        if (!aligned) {
            // For setup, a detected face establishes orientation even before it
            // fits the guide or passes liveness. The preview does not spin while probing.
            if (guided ? singleFace : embedding.has_value())
                aligned = true;
            else
                orientation = (orientation + 1) % rotations.size();
        }
        const auto matches = [&](const auto &reference) { return matching(reference, *embedding); };
        const bool match = embedding
            && (!stored || std::ranges::count_if(*stored, matches) >= 2)
            && std::ranges::all_of(std::span(samples.data(), accepted), matches);
        const auto now = Clock::now();
        const bool lostMotion = motion && (faces.rows > 1 || now - lastMatched > motionFrameGap);
        if (lostMotion) {
            if (locking)
                return Result::denied;
            accepted = 0;
            motion.reset();
        } else if (match) {
            lastMatched = now;
            if (motion) {
                // Completion must also pass the original passive model on a
                // subsequent frontal frame of the same identity.
                if (motion->finished())
                    return stored ? Result::verified : Result::enrolled;
                motion->advance(motion->prompt() == Framing::blink ? vision.eyes(image, *head) : Eyes::unknown,
                                head->yaw, now);
                state = motion->finished() ? Framing::finishing : motion->prompt();
            } else {
                samples[accepted++] = *embedding;
                state = Framing::holdStill;
                if (challenge && accepted == samples.size()) {
                    unsigned char random{};
                    if (getrandom(&random, sizeof(random), 0) != sizeof(random))
                        return Result::unavailable;
                    motion.emplace((random & 1) != 0);
                    state = motion->prompt();
                }
            }
        } else if (!motion) {
            accepted = 0;
        }
        if (guided) {
            if (!aligned && state != Framing::dark && state != Framing::multiple)
                state = Framing::searching;
            const auto movements = motion ? std::min(motion->completed(), 1U) : 0U;
            lastFraming = state;
            progress = accepted + movements;
            preview(connection, captured, aligned ? rotation : rotations.front(), state, progress, quality);
        }
        if (locking && motion && motion->prompt() != lastPrompt) {
            lastPrompt = motion->prompt();
            if (!showPrompt(connection, lastPrompt))
                return Result::unavailable;
        }
        if (!challenge && accepted == samples.size())
            return stored ? Result::verified : Result::enrolled;
        // With a challenge, read new frames promptly enough to observe a blink.
        if (!motion && (match || guided))
            next = now + captureSpacing;
    }
    return seen ? Result::noFace : Result::unavailable;
}

}
