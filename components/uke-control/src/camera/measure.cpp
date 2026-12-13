// SPDX-License-Identifier: MIT

#include <algorithm>
#include <array>
#include <cerrno>
#include <charconv>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <csignal>
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <memory>
#include <mutex>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

#include <fcntl.h>
#include <json/json.h>
#include <libcamera/control_ids.h>
#include <libcamera/formats.h>
#include <libcamera/libcamera.h>
#include <libcamera/property_ids.h>
#include <linux/dma-buf.h>
#include <linux/videodev2.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

namespace {

using namespace std::chrono_literals;
using Clock = std::chrono::steady_clock;
namespace fs = std::filesystem;
namespace lc = libcamera;

constexpr auto schema = "org.uke.control.camera.v1";
constexpr int maximumFrames = 120;
volatile std::sig_atomic_t interrupted = 0;

void interrupt(int)
{
    interrupted = 1;
}

int checkedIoctl(int fd, unsigned long request, void *argument)
{
    int result;
    do {
        result = ioctl(fd, request, argument);
    } while (result < 0 && errno == EINTR);
    return result;
}

std::string property(const fs::path &path)
{
    std::ifstream stream(path, std::ios::binary);
    std::array<char, 4096> bytes{};
    stream.read(bytes.data(), bytes.size());
    return {bytes.data(), static_cast<std::size_t>(stream.gcount())};
}

bool isUke()
{
    const auto compatible = property("/proc/device-tree/compatible");
    for (std::size_t start = 0; start < compatible.size();) {
        const auto end = compatible.find('\0', start);
        if (end == std::string::npos)
            break;
        if (std::string_view(compatible).substr(start, end - start) == "xiaomi,uke")
            return true;
        start = end + 1;
    }
    return false;
}

fs::path lensDevice(const std::string &id)
{
    if (!id.starts_with("/base/") || fs::path(id).lexically_normal() != id)
        return {};
    const auto focus = property("/sys/firmware/devicetree" + id + "/lens-focus");
    if (focus.size() != 4 || focus == std::string(4, '\0'))
        return {};

    fs::path match;
    for (const auto &node : fs::directory_iterator("/sys/class/video4linux")) {
        const auto name = node.path().filename();
        if (!name.string().starts_with("v4l-subdev") ||
            property(node.path() / "device/of_node/phandle") != focus)
            continue;
        if (!match.empty())
            return {};
        match = "/dev" / name;
    }
    return match;
}

class Lens
{
public:
    explicit Lens(const fs::path &path)
    {
        if (!path.empty())
            fd_ = open(path.c_str(), O_RDWR | O_CLOEXEC | O_NOFOLLOW);
        if (fd_ < 0)
            throw std::runtime_error("rear lens controls are unavailable to this session");

        range_.id = V4L2_CID_FOCUS_ABSOLUTE;
        v4l2_control control{range_.id, 0};
        if (checkedIoctl(fd_, VIDIOC_QUERYCTRL, &range_) < 0 ||
            range_.type != V4L2_CTRL_TYPE_INTEGER ||
            (range_.flags & (V4L2_CTRL_FLAG_DISABLED | V4L2_CTRL_FLAG_READ_ONLY | V4L2_CTRL_FLAG_INACTIVE)) ||
            range_.minimum < 0 || range_.maximum <= range_.minimum || range_.maximum > 65535 ||
            range_.step <= 0 || (range_.maximum - range_.minimum) % range_.step != 0 ||
            checkedIoctl(fd_, VIDIOC_G_CTRL, &control) < 0 ||
            control.value < range_.minimum || control.value > range_.maximum) {
            close(fd_);
            throw std::runtime_error("rear lens did not provide a valid absolute focus control");
        }
        initial_ = current_ = control.value;
    }

    ~Lens()
    {
        if (!keep_)
            move(initial_);
        close(fd_);
    }

    Lens(const Lens &) = delete;
    Lens &operator=(const Lens &) = delete;

    int initial() const { return initial_; }
    int minimum() const { return range_.minimum; }
    int maximum() const { return range_.maximum; }
    int current() const { return current_; }
    int quantize(int position) const
    {
        const int steps = (std::clamp(position, minimum(), maximum()) - minimum() + range_.step / 2)
            / range_.step;
        return minimum() + steps * range_.step;
    }

    bool move(int position)
    {
        if (current_ == position)
            return true;

        // A failing ioctl may have partially applied the move.
        current_ = -1;
        v4l2_control control{range_.id, position};
        if (checkedIoctl(fd_, VIDIOC_S_CTRL, &control) < 0)
            return false;
        current_ = position;
        return true;
    }

    void keepPosition() { keep_ = true; }

private:
    int fd_ = -1;
    v4l2_queryctrl range_{};
    int initial_ = 0;
    int current_ = 0;
    bool keep_ = false;
};

class Image
{
public:
    explicit Image(const lc::FrameBuffer::Plane &plane)
        : fd_(plane.fd.get())
    {
        const long page = sysconf(_SC_PAGESIZE);
        if (page <= 0 || plane.offset == lc::FrameBuffer::Plane::kInvalidOffset || plane.length == 0)
            throw std::runtime_error("invalid camera buffer plane");
        offset_ = plane.offset % page;
        length_ = offset_ + plane.length;
        mapping_ = mmap(nullptr, length_, PROT_READ, MAP_SHARED, fd_, plane.offset - offset_);
        if (mapping_ == MAP_FAILED)
            throw std::runtime_error("could not map the camera buffer");
    }

    ~Image() { munmap(mapping_, length_); }

    Image(const Image &) = delete;
    Image &operator=(const Image &) = delete;

    class Read
    {
    public:
        explicit Read(const Image &image) : fd_(image.fd_)
        {
            dma_buf_sync sync{DMA_BUF_SYNC_START | DMA_BUF_SYNC_READ};
            if (checkedIoctl(fd_, DMA_BUF_IOCTL_SYNC, &sync) == 0)
                synced_ = true;
            else if (errno != ENOTTY)
                throw std::runtime_error("could not synchronize the camera buffer");
            data = static_cast<const std::uint8_t *>(image.mapping_) + image.offset_;
        }

        ~Read()
        {
            if (synced_) {
                dma_buf_sync sync{DMA_BUF_SYNC_END | DMA_BUF_SYNC_READ};
                checkedIoctl(fd_, DMA_BUF_IOCTL_SYNC, &sync);
            }
        }

        Read(const Read &) = delete;
        Read &operator=(const Read &) = delete;
        const std::uint8_t *data = nullptr;

    private:
        int fd_;
        bool synced_ = false;
    };

private:
    int fd_;
    void *mapping_;
    std::size_t length_;
    std::size_t offset_;
};

class Capture
{
public:
    explicit Capture(std::shared_ptr<lc::Camera> camera)
        : camera_(std::move(camera))
    {
        const int result = camera_->acquire();
        if (result == -EBUSY)
            throw std::runtime_error("rear camera is busy; close its active preview or capture");
        if (result < 0)
            throw std::runtime_error("could not acquire the rear camera");
    }

    ~Capture()
    {
        if (started_)
            camera_->stop();
        camera_->requestCompleted.disconnect(this);
        image_.reset();
        request_.reset();
        allocator_.reset();
        camera_->release();
    }

    void start()
    {
        auto config = camera_->generateConfiguration({lc::StreamRole::Viewfinder});
        if (!config || config->empty())
            throw std::runtime_error("rear camera has no viewfinder stream");
        auto &view = config->at(0);
        view.size = {640, 480};
        view.pixelFormat = lc::formats::XBGR8888;
        if (config->validate() == lc::CameraConfiguration::Invalid ||
            view.pixelFormat != lc::formats::XBGR8888 || view.size.width < 32 ||
            view.size.height < 32 || view.size.width > 1280 || view.size.height > 960 ||
            view.stride < view.size.width * 4 || camera_->configure(config.get()) < 0)
            throw std::runtime_error("rear camera cannot configure an RGB measurement stream");

        width_ = view.size.width;
        height_ = view.size.height;
        stride_ = view.stride;
        allocator_ = std::make_unique<lc::FrameBufferAllocator>(camera_);
        if (allocator_->allocate(view.stream()) < 1 || allocator_->buffers(view.stream()).empty())
            throw std::runtime_error("could not allocate a camera buffer");
        buffer_ = allocator_->buffers(view.stream()).front().get();
        if (buffer_->planes().size() != 1 ||
            buffer_->planes().front().length < bytesRequired())
            throw std::runtime_error("invalid packed RGB camera buffer");

        image_ = std::make_unique<Image>(buffer_->planes().front());
        request_ = camera_->createRequest();
        if (!request_ || request_->addBuffer(view.stream(), buffer_) < 0)
            throw std::runtime_error("could not create a camera request");

        camera_->requestCompleted.connect(this, &Capture::completed);
        if (camera_->start() < 0)
            throw std::runtime_error("could not start the rear camera");
        started_ = true;
    }

    const lc::Request &next(Clock::time_point deadline, bool triggerFocus = false)
    {
        do {
            if (interrupted || Clock::now() >= deadline)
                throw std::runtime_error(interrupted ? "camera request interrupted" : "camera frame timed out");
            if (queued_)
                request_->reuse(lc::Request::ReuseBuffers);
            if (triggerFocus) {
                request_->controls().set(lc::controls::AfMode, lc::controls::AfModeAuto);
                request_->controls().set(lc::controls::AfTrigger, lc::controls::AfTriggerStart);
                triggerFocus = false;
            }
            {
                const std::lock_guard lock(mutex_);
                completed_ = false;
            }
            if (camera_->queueRequest(request_.get()) < 0)
                throw std::runtime_error("could not queue a camera frame");
            queued_ = true;

            std::unique_lock lock(mutex_);
            if (!condition_.wait_until(lock, deadline, [&] { return completed_; }))
                throw std::runtime_error("camera frame timed out");
            if (request_->status() != lc::Request::RequestComplete)
                throw std::runtime_error("camera request was cancelled");
        } while (buffer_->metadata().status == lc::FrameMetadata::FrameStartup);

        const auto &frame = buffer_->metadata();
        if (frame.status != lc::FrameMetadata::FrameSuccess || frame.planes().size() != 1 ||
            frame.planes()[0].bytesused < bytesRequired())
            throw std::runtime_error("camera returned an incomplete frame");
        return *request_;
    }

    bool nativeFocus() const
    {
        const auto &controls = camera_->controls();
        return controls.find(&lc::controls::AfMode) != controls.end() &&
            controls.find(&lc::controls::AfTrigger) != controls.end();
    }

    const Image &image() const { return *image_; }
    const lc::FrameMetadata &frame() const { return buffer_->metadata(); }
    unsigned int width() const { return width_; }
    unsigned int height() const { return height_; }
    unsigned int stride() const { return stride_; }

private:
    std::size_t bytesRequired() const { return std::size_t(stride_) * (height_ - 1) + width_ * 4; }

    void completed(lc::Request *)
    {
        const std::lock_guard lock(mutex_);
        completed_ = true;
        condition_.notify_one();
    }

    std::shared_ptr<lc::Camera> camera_;
    std::mutex mutex_;
    std::condition_variable condition_;
    std::unique_ptr<lc::FrameBufferAllocator> allocator_;
    lc::FrameBuffer *buffer_ = nullptr;
    std::unique_ptr<Image> image_;
    std::unique_ptr<lc::Request> request_;
    unsigned int width_ = 0;
    unsigned int height_ = 0;
    unsigned int stride_ = 0;
    bool started_ = false;
    bool queued_ = false;
    bool completed_ = false;
};

// XBGR8888 stores byte-order R, G, B, X on the little-endian tablet.
int luma(const std::uint8_t *pixel)
{
    return (54 * pixel[0] + 183 * pixel[1] + 19 * pixel[2] + 128) >> 8;
}

std::optional<double> focusScore(const Capture &capture)
{
    const Image::Read image(capture.image());
    const auto xStart = capture.width() / 4;
    const auto yStart = capture.height() / 4;
    const auto xStep = std::max(1U, capture.width() / 72);
    const auto yStep = std::max(1U, capture.height() / 72);
    const std::ptrdiff_t row = capture.stride();
    double score = 0;
    unsigned int count = 0;
    unsigned int usable = 0;
    for (auto y = yStart; y < 3 * yStart; y += yStep) {
        for (auto x = xStart; x < 3 * xStart; x += xStep) {
            const auto *pixel = image.data + row * y + 4 * x;
            ++count;
            const int centre = luma(pixel);
            if (centre < 16 || centre > 239)
                continue;

            // Sum neighbouring gradients before taking their magnitude to suppress pixel noise.
            int horizontal = 0;
            int vertical = 0;
            for (int neighbour = -1; neighbour <= 1; ++neighbour) {
                horizontal += luma(pixel + neighbour * row - 8) - luma(pixel + neighbour * row + 8);
                vertical += luma(pixel + 4 * neighbour - 2 * row) - luma(pixel + 4 * neighbour + 2 * row);
            }
            score += (std::abs(horizontal) + std::abs(vertical)) / (3.0 * (32 + centre));
            ++usable;
        }
    }
    if (usable * 4 < count)
        return std::nullopt;
    return score / usable;
}

template<typename T>
Json::Value number(const lc::ControlList &metadata, const lc::Control<T> &control)
{
    const auto value = metadata.get(control);
    return value && std::isfinite(static_cast<double>(*value)) ? Json::Value(*value) : Json::Value();
}

Json::Value measure(const Capture &capture, const lc::Request &request)
{
    const Image::Read image(capture.image());
    std::array<unsigned int, 16> histogram{};
    std::array<std::uint64_t, 3> totals{};
    unsigned int sum = 0;
    unsigned int samples = 0;
    unsigned int shadows = 0;
    unsigned int highlights = 0;

    const auto xStep = std::max(1U, capture.width() / 64);
    const auto yStep = std::max(1U, capture.height() / 64);
    for (auto y = yStep / 2; y < capture.height(); y += yStep) {
        const auto *row = image.data + std::size_t(capture.stride()) * y;
        for (auto x = xStep / 2; x < capture.width(); x += xStep) {
            const auto *pixel = row + 4 * x;
            const int brightness = luma(pixel);
            ++histogram[brightness / 16];
            sum += brightness;
            shadows += brightness <= 4;
            highlights += brightness >= 251;
            for (std::size_t channel = 0; channel < totals.size(); ++channel)
                totals[channel] += pixel[channel];
            ++samples;
        }
    }

    const auto &metadata = request.metadata();
    Json::Value result;
    result["schema"] = schema;
    result["camera"] = "rear";
    result["sequence"] = capture.frame().sequence;
    result["sensor_timestamp_ns"] = number(metadata, lc::controls::SensorTimestamp);
    result["width"] = capture.width();
    result["height"] = capture.height();
    result["exposure"]["time_us"] = number(metadata, lc::controls::ExposureTime);
    result["exposure"]["analogue_gain"] = number(metadata, lc::controls::AnalogueGain);
    result["exposure"]["digital_gain"] = number(metadata, lc::controls::DigitalGain);
    result["exposure"]["ae_state"] = number(metadata, lc::controls::AeState);
    result["exposure"]["frame_duration_us"] = number(metadata, lc::controls::FrameDuration);
    result["colour"]["temperature_k"] = number(metadata, lc::controls::ColourTemperature);
    result["colour"]["awb_locked"] = number(metadata, lc::controls::AwbLocked);
    result["colour"]["gains_rb"] = Json::nullValue;
    if (const auto gains = metadata.get(lc::controls::ColourGains);
        gains && std::isfinite((*gains)[0]) && std::isfinite((*gains)[1])) {
        result["colour"]["gains_rb"] = Json::Value(Json::arrayValue);
        result["colour"]["gains_rb"].append((*gains)[0]);
        result["colour"]["gains_rb"].append((*gains)[1]);
    }

    auto &preview = result["preview"];
    preview["encoding"] = "XBGR8888";
    preview["samples"] = samples;
    preview["luma_mean"] = double(sum) / samples;
    preview["shadow_fraction"] = double(shadows) / samples;
    preview["highlight_fraction"] = double(highlights) / samples;
    preview["luma_histogram"] = Json::Value(Json::arrayValue);
    for (auto bin : histogram)
        preview["luma_histogram"].append(bin);
    preview["rgb_mean"] = Json::Value(Json::arrayValue);
    for (auto total : totals)
        preview["rgb_mean"].append(double(total) / samples);
    return result;
}

Json::Value focusResult(const char *backend, const char *state, Clock::time_point started)
{
    Json::Value result;
    result["backend"] = backend;
    result["state"] = state;
    result["elapsed_ms"] = Json::Int64(std::chrono::duration_cast<std::chrono::milliseconds>(
        Clock::now() - started).count());
    return result;
}

Json::Value nativeFocus(Capture &capture)
{
    const auto started = Clock::now();
    const auto deadline = started + 2s;
    auto *frame = &capture.next(deadline, true);
    bool scanning = false;
    while (Clock::now() + 150ms < deadline && !interrupted) {
        const auto state = frame->metadata().get(lc::controls::AfState);
        if (state == lc::controls::AfStateScanning)
            scanning = true;
        if (scanning && state == lc::controls::AfStateFocused)
            return focusResult("libcamera", "focused", started);
        if (scanning && state == lc::controls::AfStateFailed)
            return focusResult("libcamera", "not_focused", started);
        frame = &capture.next(deadline);
    }
    return focusResult("libcamera", "not_confirmed", started);
}

void awaitLensFrame(Capture &capture, Clock::time_point deadline)
{
    // The simple pipeline reports a capture-completion timestamp. Allow
    // the rolling readout and the next exposure to follow the lens write.
    const auto moved = Clock::now();
    for (unsigned int discarded = 0; ; ++discarded) {
        const auto &metadata = capture.next(deadline).metadata();
        const auto frameDuration = metadata.get(lc::controls::FrameDuration).value_or(0);
        const auto sensorTime = capture.frame().timestamp;
        const auto now = Clock::now();
        const auto movedNs = std::chrono::duration_cast<std::chrono::nanoseconds>(moved.time_since_epoch()).count();
        const auto nowNs = std::chrono::duration_cast<std::chrono::nanoseconds>(now.time_since_epoch()).count();
        const bool usableTiming = frameDuration >= 10000 && frameDuration <= 100000 &&
            sensorTime <= std::uint64_t(nowNs) && std::uint64_t(nowNs) - sensorTime <= 500000000;
        if (usableTiming) {
            const auto exposure = metadata.get(lc::controls::ExposureTime).value_or(frameDuration);
            const auto delay = frameDuration + std::clamp<std::int64_t>(exposure, frameDuration / 2, frameDuration);
            if (sensorTime >= std::uint64_t(movedNs + delay * 1000))
                return;
        } else if (discarded >= 3) {
            return;
        }
    }
}

Json::Value actuatorFocus(Capture &capture, Lens &lens)
{
    const auto started = Clock::now();
    const auto deadline = started + 1400ms;
    struct Sample {
        int position;
        double score;
    };
    std::vector<Sample> samples;
    auto take = [&](int position) {
        if (lens.current() != position) {
            if (!lens.move(position))
                throw std::runtime_error("could not move the rear lens");
            awaitLensFrame(capture, deadline);
        }
        return focusScore(capture);
    };
    auto remember = [&](int position) {
        if (std::any_of(samples.begin(), samples.end(), [position](const auto &sample) {
                return sample.position == position;
            }))
            return;
        if (const auto score = take(position))
            samples.push_back({position, *score});
    };

    const int minimum = lens.minimum();
    const int maximum = lens.maximum();
    const int midpoint = lens.quantize(minimum + (maximum - minimum) / 2);
    const auto baseline = focusScore(capture);
    if (baseline) {
        samples.push_back({lens.initial(), *baseline});
        remember(minimum);
        remember(midpoint);
        remember(maximum);
    }

    const auto compare = [](const Sample &first, const Sample &second) { return first.score < second.score; };
    constexpr double minimumDetail = 0.018;
    constexpr double minimumRise = 1.12;
    auto distinctPeak = [&] {
        if (samples.size() < 3)
            return false;
        const auto [lowest, highest] = std::minmax_element(samples.begin(), samples.end(), compare);
        return highest->score >= minimumDetail && highest->score >= lowest->score * minimumRise;
    };

    bool focused = false;
    std::optional<double> finalScore;
    if (distinctPeak()) {
        const auto coarse = *std::max_element(samples.begin(), samples.end(), compare);
        const int quarter = (maximum - minimum) / 4;
        remember(lens.quantize(coarse.position - quarter));
        remember(lens.quantize(coarse.position + quarter));
        const auto best = *std::max_element(samples.begin(), samples.end(), compare);
        // Verify again even if the lens is already at the selected position.
        if (lens.current() == best.position) {
            capture.next(deadline);
            finalScore = focusScore(capture);
        } else {
            finalScore = take(best.position);
        }
        focused = finalScore && *finalScore >= std::max(minimumDetail, best.score * 0.90);
    }
    if (!focused && lens.current() != lens.initial()) {
        if (!lens.move(lens.initial()))
            throw std::runtime_error("could not restore the rear lens position");
        awaitLensFrame(capture, Clock::now() + 800ms);
    }
    lens.keepPosition();

    auto result = focusResult("v4l2_contrast",
        focused ? "focused" : finalScore ? "not_confirmed" : "insufficient_detail", started);
    result["position"] = lens.current();
    result["initial_position"] = lens.initial();
    result["minimum"] = minimum;
    result["maximum"] = maximum;
    result["valid_samples"] = unsigned(samples.size());
    result["contrast"] = focused && finalScore ? Json::Value(*finalScore) : Json::Value();
    return result;
}

void emit(const Json::Value &value)
{
    Json::StreamWriterBuilder writer;
    writer["indentation"] = "";
    std::cout << Json::writeString(writer, value) << std::endl;
    if (!std::cout)
        throw std::runtime_error("could not write camera measurement");
}

int run(bool autofocus, int frames)
{
    if (!isUke())
        throw std::runtime_error("built-in camera measurement requires POCO Pad X1");
    lc::CameraManager manager;
    if (manager.start() < 0)
        throw std::runtime_error("could not start libcamera");
    std::shared_ptr<lc::Camera> rear;
    for (const auto &camera : manager.cameras()) {
        if (camera->properties().get(lc::properties::Location) == lc::properties::LocationBack) {
            if (rear)
                throw std::runtime_error("multiple rear cameras were detected");
            rear = camera;
        }
    }
    if (!rear)
        throw std::runtime_error("rear camera was not detected");

    Capture capture(rear);
    capture.start();

    // Let initial exposure and the software ISP receive several completed frames.
    const auto warmupDeadline = Clock::now() + 2s;
    const lc::Request *frame = nullptr;
    for (int n = 0; n < 6; ++n)
        frame = &capture.next(warmupDeadline);

    if (autofocus) {
        Json::Value focus;
        if (capture.nativeFocus()) {
            focus = nativeFocus(capture);
        } else {
            Lens lens(lensDevice(rear->id()));
            focus = actuatorFocus(capture, lens);
        }
        auto result = measure(capture, *frame);
        result["focus"] = std::move(focus);
        emit(result);
        return result["focus"]["state"] == "focused" ? 0 : 2;
    }

    for (int n = 0; n < frames; ++n) {
        if (n)
            frame = &capture.next(Clock::now() + 1200ms);
        emit(measure(capture, *frame));
    }
    return 0;
}

int usage()
{
    std::cerr << "Usage: ukectl camera measure [--frames 1..120] [--json]\n"
                 "       ukectl camera autofocus [--json]\n";
    return 64;
}

} // namespace

int main(int argc, char **argv)
{
    if (argc < 2)
        return usage();
    const std::string_view mode(argv[1]);
    if (mode != "measure" && mode != "autofocus")
        return usage();

    int frames = 1;
    if (argc == 4 && mode == "measure" && std::string_view(argv[2]) == "--frames") {
        const std::string_view value(argv[3]);
        const auto end = value.data() + value.size();
        const auto parsed = std::from_chars(value.data(), end, frames);
        if (parsed.ec != std::errc() || parsed.ptr != end || frames < 1 || frames > maximumFrames)
            return usage();
    } else if (argc != 2) {
        return usage();
    }

    std::signal(SIGHUP, interrupt);
    std::signal(SIGINT, interrupt);
    std::signal(SIGTERM, interrupt);
    std::signal(SIGPIPE, SIG_IGN);
    try {
        return run(mode == "autofocus", frames);
    } catch (const std::exception &error) {
        Json::Value result;
        result["schema"] = schema;
        result["camera"] = "rear";
        result["error"] = error.what();
        if (std::cout)
            emit(result);
        return 1;
    }
}
