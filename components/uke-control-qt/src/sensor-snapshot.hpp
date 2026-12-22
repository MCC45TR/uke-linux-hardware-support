// SPDX-License-Identifier: MIT
#pragma once

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QVariantMap>
#include <QStringList>
#include <cmath>
#include <optional>

namespace uq {
// A snapshot is scoped to the switches the caller observed as enabled.
// Keep zero distinct from no report and preserve integer precision in QML.
inline std::optional<QVariantMap> sensorSnapshot(const QByteArray &bytes,
                                                const QVariantMap &entries) {
  const auto data = QJsonDocument::fromJson(bytes).object();
  const auto samples = data.value("samples");
  if (!samples.isArray() || samples.toArray().size() > entries.size())
    return std::nullopt;
  QVariantMap out;
  for (const auto &item : samples.toArray()) {
    const auto row = item.toObject();
    const auto name = row.value("name").toString();
    const auto entry = entries.value(name).toMap();
    const auto sequence = row.value("sequence").toInteger();
    const auto value = row.value("value").toInteger();
    if (name.isEmpty() || out.contains(name) || !entry.value("enabled").toBool() ||
        !entry.value("ready").toBool() || sequence <= 0 || row.value("ticks").toInteger() <= 0 ||
        !row.value("value").isDouble() || QJsonValue(value) != row.value("value"))
      return std::nullopt;
    out.insert(name, QVariantMap{{"sequence", QString::number(sequence)}, {"raw", QString::number(value)}});
  }
  const auto vectors = data.value("algorithm_samples");
  if (!vectors.isUndefined() && !vectors.isArray()) return std::nullopt;
  if (vectors.toArray().size() > 5) return std::nullopt;
  for (const auto &item : vectors.toArray()) {
    const auto row = item.toObject();
    const auto name = row.value("name").toString();
    const auto entry = entries.value(name).toMap();
    const auto sequence = row.value("sequence").toInteger();
    const auto values = row.value("values").toArray();
    const int width = name == "screen_down" ? 2 : name == "eqm" ? 16 : name == "amd" ? 1 :
                      (name == "device_mode" || name == "gyro_rot_matrix") ? 9 : 0;
    if (!width || values.size() != width || out.contains(name) ||
        !entry.value("enabled").toBool() || !entry.value("ready").toBool() ||
        sequence <= 0 || row.value("ticks").toInteger() <= 0) return std::nullopt;
    QStringList fields;
    for (const auto &v : values) {
      if (v.isNull() && name == "device_mode") {
        fields << QStringLiteral("—");
        continue;
      }
      if (!v.isDouble() || !std::isfinite(v.toDouble())) return std::nullopt;
      if ((name == "amd" || name == "device_mode") &&
          (v.toInteger(-1) < 0 || v.toInteger(-1) > 2)) return std::nullopt;
      fields << QString::number(v.toDouble(), 'g', 9);
    }
    out.insert(name, QVariantMap{{"sequence", QString::number(sequence)},
                                 {"raw", fields.join(QStringLiteral(", "))}});
  }
  return out;
}
}
