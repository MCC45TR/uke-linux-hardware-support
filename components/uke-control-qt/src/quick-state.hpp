// SPDX-License-Identifier: MIT
#pragma once
#include <QDateTime>
#include <QJsonObject>
#include <QVariant>
#include <optional>

namespace uq {
// One read per source. Invalidating a result does not implicitly start a
// replacement (the service may have disappeared). Requests coalesce while
// the current read finishes or an event is being debounced.
class LatestRead {
public:
    void invalidate() { ++generation; pending = false; }
    void request() { ++generation; pending = true; }
    bool start() {
        if (!pending || running) return false;
        pending = false;
        running = generation;
        return true;
    }
    bool finish() {
        if (!running) return false;
        const bool current = *running == generation;
        running.reset();
        return current;
    }
    bool active() const { return running.has_value(); }
    bool waiting() const { return pending; }

private:
    quint64 generation = 0;
    std::optional<quint64> running;
    bool pending = false;
};

inline bool usesAlarm(const QVariantMap &session) {
    return session.value("night").toBool() && session.value("wake") == "alarm";
}

// An empty time means there is no alarm in the next twelve hours. An
// invalid report must not be displayed as a successful empty calendar.
inline std::optional<QString> nextAlarm(const QJsonObject &data, qint64 now) {
    if (data["unix"].isNull() && data["time"].isNull()) return QString{};
    const auto alarm = data["unix"].toInteger(-1);
    if (alarm <= now || alarm - now > 86400 || !data["time"].isString()) return {};
    const auto time = QDateTime::fromSecsSinceEpoch(alarm).toString("HH:mm");
    if (time.isEmpty() || data["time"].toString() != time) return {};
    return alarm - now <= 43200 ? time : QString{};
}

// Only BlueZ's documented BYTE is a battery report. toInt() would turn
// an unreadable value into a convincing 0%.
inline int penLevel(const QVariant &percentage) {
    if (percentage.metaType().id() != QMetaType::UChar) return -1;
    const int level = percentage.value<uchar>();
    return level <= 100 ? level : -1;
}
} // namespace uq
