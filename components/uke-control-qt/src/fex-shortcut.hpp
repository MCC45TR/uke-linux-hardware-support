// SPDX-License-Identifier: MIT
#pragma once
#include <QString>
#include <QVariantMap>

namespace uq {
bool fexAvailable();
bool fexVulkanAvailable();
QVariantMap createFexShortcut(const QString &name, const QString &application,
                             const QString &argumentLines, const QString &directory,
                             bool vulkan, bool terminal);
} // namespace uq
