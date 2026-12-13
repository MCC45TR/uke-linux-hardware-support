// SPDX-License-Identifier: MIT
#pragma once

#include <QVariantMap>

namespace uq::cpuBoostShortcut {
QVariantMap update(const QString &applications, const QString &executable, int minimum, int duration, bool remove);
} // namespace uq::cpuBoostShortcut
