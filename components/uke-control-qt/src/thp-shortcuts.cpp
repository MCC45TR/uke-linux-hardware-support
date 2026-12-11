// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "cpu-boost-shortcut.hpp"
#include "desktop-shortcut.hpp"
#include <KLocalizedString>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QStandardPaths>
#include <QtConcurrent/QtConcurrentRun>

namespace uq {
namespace {
QVariantMap updateShortcut(const QString &executable, const QString &mode, bool remove) {
    const QFileInfo program(executable);
    if (!desktopShortcut::isSupportedExecutablePath(executable) || (mode != "advised" && mode != "off"))
        return {{"message", i18n("Choose an executable with an absolute path and no percent signs or control characters.")}};
    if (!remove && (!program.isFile() || !program.isExecutable()))
        return {{"message", i18n("Choose an executable file.")}};

    const auto dataDir = QStandardPaths::writableLocation(QStandardPaths::ApplicationsLocation);
    if (dataDir.isEmpty())
        return {{"message", i18n("The Applications menu folder is unavailable.")}};
    const QDir menu(dataDir);
    const auto id = QCryptographicHash::hash(executable.toUtf8(), QCryptographicHash::Sha256).toHex();
    const auto path = menu.filePath(QStringLiteral("org.uke.Thp.%1.%2.desktop").arg(QString::fromLatin1(id), mode));

    const auto name = desktopShortcut::escapeName(program.fileName());
    const auto contents = QStringLiteral(
        "[Desktop Entry]\nType=Application\nName=%1 (THP %2)\n"
        "TryExec=/usr/bin/ukectl\nExec=/usr/bin/ukectl thp run %2 -- %3\n"
        "Icon=applications-system\nTerminal=false\nCategories=Utility;\n").arg(name, mode, desktopShortcut::quoteArgument(executable)).toUtf8();

    if (remove) {
        const QFileInfo entry(path);
        QFile file(path);
        if (entry.isSymLink() || !entry.isFile() || !file.open(QIODevice::ReadOnly)
            || file.read(contents.size() + 1) != contents || !file.remove())
            return {{"message", i18n("The matching shortcut could not be removed. It may be missing or changed.")}};
        return {{"done", true}, {"message", i18n("Shortcut removed from the Applications menu.")}};
    }

    const auto published = desktopShortcut::publish(path, contents);
    if (published == desktopShortcut::Result::directoryError)
        return {{"message", i18n("The Applications menu folder could not be created.")}};
    if (published == desktopShortcut::Result::writeError)
        return {{"message", i18n("The shortcut could not be written.")}};
    if (published == desktopShortcut::Result::publishError)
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

void Settings::updateCpuBoostShortcut(const QString &executable, int minimum, int duration, bool remove) {
    if (!topic_ || topic_->id != "profiles" || restricted_ || fixture_.enabled || cpuBoostShortcut_.value("busy").toBool())
        return;

    const auto applications = QStandardPaths::writableLocation(QStandardPaths::ApplicationsLocation);
    connect(&cpuBoostShortcutJob_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        cpuBoostShortcut_ = cpuBoostShortcutJob_.result();
        emit cpuBoostShortcutChanged();
    }, Qt::SingleShotConnection);
    cpuBoostShortcut_ = {{"busy", true}};
    cpuBoostShortcutJob_.setFuture(QtConcurrent::run(cpuBoostShortcut::update, applications, executable,
                                                    minimum, duration, remove));
    emit cpuBoostShortcutChanged();
}
}
