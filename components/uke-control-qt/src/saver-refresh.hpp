// SPDX-License-Identifier: MIT
#pragma once
#include <QJsonArray>
#include <QJsonObject>
#include <QRegularExpression>
#include <cmath>

namespace uq {
struct SaverRefresh {
    QString connector;
    QJsonObject current, sixty;

    static bool valid(const QJsonObject &mode) {
        static const QRegularExpression digits("\\A[0-9]{1,32}\\z");
        return digits.match(mode["id"].toString()).hasMatch() &&
               mode["size"].toObject()["width"].toInt() > 0 &&
               mode["size"].toObject()["height"].toInt() > 0 &&
               mode["refreshRate"].toDouble() > 0;
    }
    static bool matches(const QJsonObject &mode, const QJsonObject &other) {
        return valid(mode) && mode["size"] == other["size"] &&
               std::abs(mode["refreshRate"].toDouble() - other["refreshRate"].toDouble()) < 0.01;
    }
    static bool isSixty(const QJsonObject &mode) {
        return std::abs(mode["refreshRate"].toDouble() - 60.) < 0.1;
    }
    QJsonArray modes;
    static SaverRefresh read(const QJsonObject &root) {
        SaverRefresh s;
        static const QRegularExpression internal("\\ADSI-[0-9]+\\z");
        for (const auto &entry : root["outputs"].toArray()) {
            const auto out = entry.toObject();
            const auto name = out["name"].toString();
            if (out["type"].toInt() != 7 || !internal.match(name).hasMatch() ||
                !out["enabled"].toBool() || !out["connected"].toBool()) continue;
            if (!s.connector.isEmpty()) return {};
            s.connector = name;
            s.modes = out["modes"].toArray();
            for (const auto &value : s.modes) {
                const auto mode = value.toObject();
                if (valid(mode) && mode["id"] == out["currentModeId"]) s.current = mode;
            }
            for (const auto &value : s.modes) {
                const auto mode = value.toObject();
                if (valid(mode) && mode["size"] == s.current["size"] && isSixty(mode)) {
                    s.sixty = mode;
                    break;
                }
            }
        }
        return s;
    }
    QJsonObject target(bool saver, const QJsonObject &record) const {
        if (!valid(current)) return {};
        if (record.isEmpty())
            return saver && current["refreshRate"].toDouble() > 60.1 ? sixty : QJsonObject{};
        if (saver || record["output"].toString() != connector ||
            !matches(current, record["applied"].toObject()) || !isSixty(current)) return {};
        const auto original = record["original"].toObject();
        if (original["size"] != current["size"] || original["refreshRate"].toDouble() <= 60.1) return {};
        for (const auto &entry : modes)
            if (matches(entry.toObject(), original)) return entry.toObject();
        return {};
    }
};
}
