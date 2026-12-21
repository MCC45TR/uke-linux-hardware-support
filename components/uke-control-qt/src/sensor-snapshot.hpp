// SPDX-License-Identifier: MIT
#pragma once

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QVariantMap>
#include <optional>

namespace uq {
// A snapshot is scoped to the switches the caller observed as enabled.
// Keep zero distinct from no report and preserve integer precision in QML.
inline std::optional<QVariantMap> sensorSnapshot(const QByteArray &bytes,
                                                const QVariantMap &entries) {
  const auto samples = QJsonDocument::fromJson(bytes).object().value("samples");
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
  return out;
}
}
