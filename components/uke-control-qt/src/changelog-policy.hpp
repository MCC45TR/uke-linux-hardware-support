// SPDX-License-Identifier: MIT
#pragma once
#include <QSet>
#include <QVariant>
#include <QVersionNumber>

namespace uq::changelog {
// A cached or truncated response must not hide any bundled release.
inline bool coversHistory(const QVariantList &newer, const QVariantList &bundled) {
  if (newer.isEmpty()) return false;
  if (bundled.isEmpty()) return true;
  QSet<QString> versions;
  for (const auto &item : newer)
    versions.insert(item.toMap().value("version").toString());
  for (const auto &item : bundled)
    if (!versions.contains(item.toMap().value("version").toString())) return false;
  const auto version = [](const QVariant &item) {
    return QVersionNumber::fromString(item.toMap().value("version").toString().section(' ', -1));
  };
  return version(newer.first()) >= version(bundled.first());
}
} // namespace uq::changelog
