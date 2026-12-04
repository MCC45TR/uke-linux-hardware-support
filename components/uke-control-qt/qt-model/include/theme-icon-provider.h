// SPDX-License-Identifier: MIT
#pragma once
#include <QIcon>

namespace uq::qt {
inline bool hasThemeIcon(const QString &name) noexcept {
  return QIcon::hasThemeIcon(name);
}
}
