// SPDX-License-Identifier: MIT
#ifndef UKE_KEYBOARD_QT_GRIP_H
#define UKE_KEYBOARD_QT_GRIP_H

#include <QtCore/QDir>
#include <QtCore/QFile>
#include <QtCore/QFutureWatcher>
#include <QtCore/QPromise>
#include <QtCore/QThreadPool>
#include <algorithm>
#include <array>
#include <optional>
#include <time.h>

namespace uke {

// Read exactly the physical SSC channel. A direct IIO read owns a temporary
// kernel reference. Do not claim a buffer or modify Control's subscriptions.
inline std::optional<int> readPhysicalSar(const QDir &devices) {
    const auto names = devices.entryList({QStringLiteral("iio:device*")}, QDir::Dirs, QDir::Unsorted);
    for (const auto &name : names) {
        const QDir device(devices.filePath(name));
        const auto read = [&device](const char *attribute) {
            QFile file(device.filePath(QString::fromLatin1(attribute)));
            if (!file.open(QIODevice::ReadOnly | QIODevice::Unbuffered))
                return QByteArray();
            const auto data = file.read(64);
            return data.size() < 64 ? data.trimmed() : QByteArray();
        };
        if (read("name") != "uke-ssc-sar-sensor" || read("ssc_physical") != "1"
            || read("ssc_firmware_name") != "semtech_sx937x_0"
            || read("ssc_proximity_input_abi") != "0")
            continue;
        bool valid = false;
        const auto raw = read("in_proximity_raw");
        const int value = raw.toInt(&valid);
        if (valid && QByteArray::number(value) == raw && read("name") == "uke-ssc-sar-sensor")
            return value;
    }
    return std::nullopt;
}

// Only distinguish two repeatable signal ranges for this session. Neither
// polarity, hand, pressure nor distance can be inferred from the raw code.
class SarLevels {
    std::array<int, 16> samples{};
    int count = 0, cursor = 0;
    int candidate = 0, selected = 0;
    qint64 last = -1;
    struct Range { qint64 low, high; };
    Range lower{}, upper{};
    int misses = 0;
    static constexpr qint64 freshnessMs = 6500;

    bool separate() {
        if (count < 8)
            return false;
        auto values = samples;
        std::sort(values.begin(), values.begin() + count);
        qint64 gap = 0;
        int cut = 0;
        for (int i = 3; i <= count - 3; ++i) {
            const auto step = qint64(values[i]) - values[i - 1];
            if (step > gap) {
                gap = step;
                cut = i;
            }
        }
        if (!cut)
            return false;
        const qint64 width = qMax(qint64(values[cut - 1]) - values[0],
                                  qint64(values[count - 1]) - values[cut]);
        if (gap <= 3 * qMax<qint64>(1, width))
            return false;
        const auto margin = gap / 4;
        lower = {values[0] - margin, values[cut - 1] + margin};
        upper = {values[cut] - margin, values[count - 1] + margin};
        return true;
    }

public:
    int level(qint64 now) const {
        return last >= 0 && now >= last && now - last <= freshnessMs ? selected : 0;
    }
    void pause() { last = -1; candidate = selected = 0; }
    void observe(int raw, qint64 now) {
        if (last < 0 || now < last || now - last > freshnessMs)
            pause();
        last = now;
        if (upper.low <= lower.high) {
            samples[cursor] = raw;
            cursor = (cursor + 1) % int(samples.size());
            count = qMin(count + 1, int(samples.size()));
            if (!separate())
                return;
            samples = {};
        }
        const int match = raw >= lower.low && raw <= lower.high ? 1
            : raw >= upper.low && raw <= upper.high ? 2 : 0;
        selected = candidate == match ? match : 0;
        candidate = match;
        misses = match ? 0 : misses + 1;
        if (misses >= 4)
            *this = {};
    }
};

// Demand driven. One outstanding read at most, no timer or dedicated thread.
// CLOCK_BOOTTIME also expires a reading across system suspend.
class GripSampler {
    using Result = std::optional<int>;
    using Reader = Result (*)();
    using Clock = qint64 (*)();
    const Reader read;
    const Clock now;
    QFutureWatcher<Result> watcher;
    SarLevels levels;
    qint64 next = 0, requested = 0;
    bool busy = false, discard = false;

    static Result sampleDevice() {
        return readPhysicalSar(QDir(QStringLiteral("/sys/bus/iio/devices")));
    }

    static qint64 bootTime() {
        timespec t{};
        clock_gettime(CLOCK_BOOTTIME, &t);
        return t.tv_sec * 1000 + t.tv_nsec / 1000000;
    }

public:
    explicit GripSampler(Reader reader = sampleDevice, Clock clock = bootTime)
        : read(reader), now(clock) {
        QObject::connect(&watcher, &QFutureWatcher<Result>::finished, &watcher, [this] {
            busy = false;
            const auto timestamp = now();
            const auto sample = watcher.isCanceled() ? Result{} : watcher.future().takeResult();
            if (discard || timestamp - requested > 1500) {
                levels.pause();
                return;
            }
            if (sample) {
                levels.observe(*sample, timestamp);
                if (levels.level(timestamp))
                    next = requested + 4000;
            } else {
                levels.pause();
                next = timestamp + 30000;
            }
        });
    }

    int level() const { return levels.level(now()); }
    bool pending() const { return busy; }
    ~GripSampler() { pause(); }

    void pause() {
        discard = true;
        if (busy)
            watcher.cancel();
        levels.pause();
    }

    void reset() {
        pause();
        levels = {};
    }

    void request() {
        const auto timestamp = now();
        if (busy || timestamp < next)
            return;
        requested = timestamp;
        next = timestamp + 2000;
        QPromise<Result> promise;
        auto future = promise.future();
        promise.start();
        if (!QThreadPool::globalInstance()->tryStart([job = std::move(promise), sensor = read]() mutable {
            if (!job.isCanceled())
                job.addResult(sensor());
            job.finish();
        }))
            return;
        discard = false;
        busy = true;
        watcher.setFuture(future);
    }
};
}
#endif
