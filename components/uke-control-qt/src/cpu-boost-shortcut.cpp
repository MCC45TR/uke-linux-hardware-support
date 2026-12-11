// SPDX-License-Identifier: MIT
#include "cpu-boost-shortcut.hpp"
#include "desktop-shortcut.hpp"
#include <KLocalizedString>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>

namespace uq::cpuBoostShortcut {
namespace {
bool allowedHint(int minimum, int duration) {
    return minimum >= 5 && minimum <= 40 && duration >= 100 && duration <= 5000;
}

QByteArray entry(const QString &executable, int minimum, int duration) {
    const auto name = desktopShortcut::escapeName(QFileInfo(executable).fileName());
    return QStringLiteral(
        "[Desktop Entry]\nType=Application\nName=%1 (CPU boost)\nName[tr]=%1 (CPU başlangıç ipucu)\n"
        "TryExec=/usr/bin/ukectl\nExec=/usr/bin/ukectl cpu-boost run %2 %3 -- %4\n"
        "Icon=applications-system\nTerminal=false\nCategories=Utility;\n"
    ).arg(name).arg(minimum).arg(duration).arg(desktopShortcut::quoteArgument(executable)).toUtf8();
}

bool removeOwnedEntry(const QString &path, const QString &executable) {
    const QFileInfo info(path);
    QFile file(path);
    if (info.isSymLink() || !info.isFile() || !file.open(QIODevice::ReadOnly))
        return false;
    const auto contents = file.read(65537);
    static const QRegularExpression exec(QStringLiteral("\\nExec=/usr/bin/ukectl cpu-boost run ([0-9]{1,2}) ([0-9]{3,4}) -- "));
    const auto command = exec.match(QString::fromUtf8(contents));
    if (!command.hasMatch())
        return false;
    const auto minimum = command.captured(1).toInt();
    const auto duration = command.captured(2).toInt();
    // The original hint may differ from the current controls. Match its entire entry before deletion.
    return allowedHint(minimum, duration) && contents == entry(executable, minimum, duration) && file.remove();
}
}

QVariantMap update(const QString &applications, const QString &executable, int minimum, int duration, bool remove) {
    if (!desktopShortcut::isSupportedExecutablePath(executable))
        return {{"message", i18n("Choose an executable with an absolute path and no percent signs or control characters.")}};
    const QFileInfo program(executable);
    if (!remove && (!program.isFile() || !program.isExecutable()))
        return {{"message", i18n("Choose an executable file.")}};
    if (!remove && !allowedHint(minimum, duration))
        return {{"message", i18n("Choose a CPU hint from 5 to 40 percent and a duration from 100 to 5000 milliseconds.")}};
    if (applications.isEmpty())
        return {{"message", i18n("The Applications menu folder is unavailable.")}};

    const auto id = QCryptographicHash::hash(executable.toUtf8(), QCryptographicHash::Sha256).toHex();
    const auto path = QDir(applications).filePath(QStringLiteral("org.uke.CpuBoost.%1.desktop").arg(QString::fromLatin1(id)));
    if (remove) {
        if (!removeOwnedEntry(path, executable))
            return {{"message", i18n("The matching shortcut could not be removed. It may be missing or changed.")}};
        return {{"done", true}, {"message", i18n("Shortcut removed from the Applications menu.")}};
    }

    switch (desktopShortcut::publish(path, entry(executable, minimum, duration))) {
    case desktopShortcut::Result::directoryError:
        return {{"message", i18n("The Applications menu folder could not be created.")}};
    case desktopShortcut::Result::writeError:
        return {{"message", i18n("The shortcut could not be written.")}};
    case desktopShortcut::Result::publishError:
        return {{"message", i18n("The shortcut could not be created. Check whether it already exists.")}};
    case desktopShortcut::Result::created:
        return {{"done", true}, {"message", i18n("Shortcut added to the Applications menu.")}};
    }
    Q_UNREACHABLE();
}
} // namespace uq::cpuBoostShortcut
