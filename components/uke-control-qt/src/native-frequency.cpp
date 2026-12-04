// SPDX-License-Identifier: MIT
#include "frequency-source.hpp"
#include "native.hpp"

#include <memory>

namespace uq {
QString frequencyRefusal(const QJsonObject &device, const QString &field, const QString &value) {
  const auto json = QJsonDocument(device).toJson(QJsonDocument::Compact);
  const auto key = field.toUtf8();
  const auto requested = value.toUtf8();
  const std::unique_ptr<char, decltype(&uke_qt_text_drop)> error(
      uke_qt_frequency_refusal(json.constData(), key.constData(), requested.constData()), uke_qt_text_drop);
  return error ? QString::fromUtf8(error.get()) : QStringLiteral("provider_not_supported");
}
}
