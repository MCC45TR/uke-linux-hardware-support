// SPDX-License-Identifier: MIT
#include "desktop-shortcut.hpp"
#include <QDir>
#include <QFileInfo>
#include <QTemporaryFile>
#include <unistd.h>

namespace uq::desktopShortcut {
QString quoteArgument(QString argument) {
    // Apply argument quoting before desktop-entry string escaping.
    argument.replace('%', QStringLiteral("%%"));
    argument.replace('\\', QStringLiteral("\\\\"));
    for (const auto character : {QChar('"'), QChar('`'), QChar('$')})
        argument.replace(character, QStringLiteral("\\") + character);
    argument.replace('\\', QStringLiteral("\\\\"));
    return QChar('"') + argument + QChar('"');
}

Result publish(const QString &path, const QByteArray &contents) {
    const auto directory = QFileInfo(path).dir();
    if (!QDir().mkpath(directory.absolutePath()))
        return Result::directoryError;

    QTemporaryFile file(directory.filePath(QStringLiteral(".uke-shortcut-XXXXXX")));
    if (!file.open() || file.write(contents) != contents.size() || !file.flush())
        return Result::writeError;

    // Publish the complete file without replacing another entry of the same name.
    if (::link(QFile::encodeName(file.fileName()).constData(), QFile::encodeName(path).constData()) != 0)
        return Result::publishError;
    return Result::created;
}
} // namespace uq::desktopShortcut
