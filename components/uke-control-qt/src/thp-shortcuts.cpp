// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KLocalizedString>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>
#include <QStandardPaths>
#include <QTemporaryFile>
#include <QtConcurrent/QtConcurrentRun>
#include <unistd.h>

namespace uq {
namespace {
QVariantMap updateShortcut(const QString &executable, const QString &mode, bool remove) {
    const QFileInfo program(executable);
    // Field codes are undefined inside quoted Exec arguments.
    static const QRegularExpression unsupported(QStringLiteral("[\\x00-\\x1f\\x7f%]"));
    if (!program.isAbsolute() || executable.size() > 4095 || unsupported.match(executable).hasMatch()
        || program.fileName().isEmpty() || executable.endsWith('/')
        || (mode != "advised" && mode != "off"))
        return {{"message", i18n("Choose an executable with an absolute path and no percent signs or control characters.")}};
    if (!remove && (!program.isFile() || !program.isExecutable()))
        return {{"message", i18n("Choose an executable file.")}};

    const auto dataDir = QStandardPaths::writableLocation(QStandardPaths::ApplicationsLocation);
    if (dataDir.isEmpty())
        return {{"message", i18n("The Applications menu folder is unavailable.")}};
    const QDir menu(dataDir);
    const auto id = QCryptographicHash::hash(executable.toUtf8(), QCryptographicHash::Sha256).toHex();
    const auto path = menu.filePath(QStringLiteral("org.uke.Thp.%1.%2.desktop").arg(QString::fromLatin1(id), mode));

    // Apply the Exec quoting rules before the desktop entry string escaping.
    auto argument = executable;
    argument.replace('\\', QStringLiteral("\\\\"));
    for (const auto character : {QChar('"'), QChar('`'), QChar('$')})
        argument.replace(character, QStringLiteral("\\") + character);
    argument.replace('\\', QStringLiteral("\\\\"));
    auto name = program.fileName();
    name.replace('\\', QStringLiteral("\\\\"));
    name.replace(' ', QStringLiteral("\\s"));
    const auto contents = QStringLiteral(
        "[Desktop Entry]\nType=Application\nName=%1 (THP %2)\n"
        "TryExec=/usr/bin/ukectl\nExec=/usr/bin/ukectl thp run %2 -- \"%3\"\n"
        "Icon=applications-system\nTerminal=false\nCategories=Utility;\n").arg(name, mode, argument).toUtf8();

    if (remove) {
        const QFileInfo entry(path);
        QFile file(path);
        if (entry.isSymLink() || !entry.isFile() || !file.open(QIODevice::ReadOnly)
            || file.read(contents.size() + 1) != contents || !file.remove())
            return {{"message", i18n("The matching shortcut could not be removed. It may be missing or changed.")}};
        return {{"done", true}, {"message", i18n("Shortcut removed from the Applications menu.")}};
    }

    if (!QDir().mkpath(dataDir))
        return {{"message", i18n("The Applications menu folder could not be created.")}};
    QTemporaryFile file(menu.filePath(QStringLiteral(".uke-thp-XXXXXX")));
    if (!file.open() || file.write(contents) != contents.size() || !file.flush())
        return {{"message", i18n("The shortcut could not be written.")}};
    if (::link(QFile::encodeName(file.fileName()).constData(), QFile::encodeName(path).constData()) != 0)
        return {{"message", i18n("The shortcut could not be created. Check whether it already exists.")}};
    return {{"done", true}, {"message", i18n("Shortcut added to the Applications menu.")}};
}
}

void Settings::updateThpShortcut(const QString &executable, const QString &mode, bool remove) {
    if (!topic_ || topic_->id != "profiles" || restricted_ || fixture_.enabled || thpShortcut_.value("busy").toBool())
        return;

    connect(&thpShortcutJob_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        thpShortcut_ = thpShortcutJob_.result();
        emit thpShortcutChanged();
    }, Qt::SingleShotConnection);
    thpShortcut_ = {{"busy", true}};
    thpShortcutJob_.setFuture(QtConcurrent::run(updateShortcut, executable, mode, remove));
    emit thpShortcutChanged();
}
}
