// SPDX-License-Identifier: MIT
#pragma once
#include <QByteArray>
#include <QString>

namespace uq::desktopShortcut {
enum class Result { created, directoryError, writeError, publishError };

QString quoteArgument(QString argument);
bool isSupportedExecutablePath(const QString &path);
QString escapeName(QString name);
Result publish(const QString &path, const QByteArray &contents);
} // namespace uq::desktopShortcut
