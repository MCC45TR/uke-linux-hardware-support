// SPDX-License-Identifier: MIT
#include "desktop-shortcut.hpp"
#include <QDir>
#include <QFileInfo>
#include <QRegularExpression>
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

bool isSupportedExecutablePath(const QString &path) {
    // Field codes are undefined inside quoted Exec arguments.
    static const QRegularExpression unsupported(QStringLiteral("[\\x00-\\x1f\\x7f%]"));
    const QFileInfo program(path);
    return program.isAbsolute() && path.size() <= 4095 && !unsupported.match(path).hasMatch()
        && !program.fileName().isEmpty() && !path.endsWith('/');
}

QString escapeName(QString name) {
    name.replace('\\', QStringLiteral("\\\\"));
    name.replace(' ', QStringLiteral("\\s"));
    return name;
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
