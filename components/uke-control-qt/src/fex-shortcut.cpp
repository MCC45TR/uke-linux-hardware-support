// SPDX-License-Identifier: MIT
#include "fex-shortcut.hpp"
#include "desktop-shortcut.hpp"
#include <KLocalizedString>
#include <QCryptographicHash>
#include <QDir>
#include <QFileInfo>
#include <QRegularExpression>
#include <QStandardPaths>
#include <algorithm>

namespace uq {
namespace {
const auto fex = QStringLiteral("/usr/bin/FEX");
const auto fexVulkan = QStringLiteral("/usr/bin/uke-fex-vulkan");

bool printable(const QString &text) {
    static const QRegularExpression controls(QStringLiteral("[\\x00-\\x1f\\x7f]"));
    return !controls.match(text).hasMatch();
}

bool absolutePath(const QString &path) {
    return path.startsWith('/') && path.toUtf8().size() < 4096 && printable(path);
}

QString escapeValue(QString value) {
    return value.replace('\\', QStringLiteral("\\\\")).replace(' ', QStringLiteral("\\s"));
}

QVariantMap refused(const QString &message) {
    return {{QStringLiteral("message"), message}};
}
} // namespace

bool fexAvailable() { return QFileInfo(fex).isExecutable(); }
bool fexVulkanAvailable() { return fexAvailable() && QFileInfo(fexVulkan).isExecutable(); }

QVariantMap createFexShortcut(const QString &name, const QString &application,
                             const QString &argumentLines, const QString &directory,
                             bool vulkan, bool terminal) {
    const auto title = name.trimmed();
    if (!fexAvailable() || (vulkan && !fexVulkanAvailable()))
        return refused(i18n("The selected FEX launch mode is unavailable."));
    if (title.isEmpty() || title.size() > 128 || !printable(name))
        return refused(i18n("Enter a valid launcher name of up to 128 characters."));
    // The Fedora guest may provide this path even when it is absent on the host.
    if (!absolutePath(application) || application.endsWith('/'))
        return refused(i18n("Enter the absolute path to the application."));
    if (!directory.isEmpty() && (!absolutePath(directory) || !QFileInfo(directory).isDir()))
        return refused(i18n("Choose an existing local working directory."));

    auto arguments = argumentLines.isEmpty() ? QStringList{} : argumentLines.split('\n');
    if (argumentLines.endsWith('\n'))
        arguments.removeLast();
    if (argumentLines.toUtf8().size() > 32768 || !std::all_of(arguments.cbegin(), arguments.cend(), printable))
        return refused(i18n("Enter one argument per line, with no control characters."));

    const auto applications = QStandardPaths::writableLocation(QStandardPaths::ApplicationsLocation);
    if (applications.isEmpty())
        return refused(i18n("The Applications menu folder is unavailable."));
    const auto id = QCryptographicHash::hash(title.toUtf8(), QCryptographicHash::Sha256).toHex();
    const auto path = QDir(applications).filePath(QStringLiteral("org.uke.Fex.%1.desktop").arg(QString::fromLatin1(id)));

    const auto launcher = vulkan ? fexVulkan : fex;
    QStringList command{launcher};
    if (vulkan)
        command << QStringLiteral("--");
    command << desktopShortcut::quoteArgument(application);
    for (const auto &argument : arguments)
        command << desktopShortcut::quoteArgument(argument);
    auto entry = QStringLiteral("[Desktop Entry]\nType=Application\nName=%1\n"
                                "TryExec=%2\nExec=%3\nIcon=application-x-executable\n"
                                "Terminal=%4\nCategories=Utility;\n")
        .arg(escapeValue(title), launcher, command.join(' '),
             terminal ? QStringLiteral("true") : QStringLiteral("false"));
    if (!directory.isEmpty())
        entry += QStringLiteral("Path=%1\n").arg(escapeValue(directory));

    switch (desktopShortcut::publish(path, entry.toUtf8())) {
    case desktopShortcut::Result::created:
        return {{QStringLiteral("done"), true}, {QStringLiteral("message"), i18n("Launcher added to the Applications menu.")}};
    case desktopShortcut::Result::directoryError:
        return refused(i18n("The Applications menu folder could not be created."));
    case desktopShortcut::Result::writeError:
        return refused(i18n("The launcher could not be written."));
    case desktopShortcut::Result::publishError:
        return refused(i18n("The launcher could not be created. Check whether the name already exists."));
    }
    return {};
}
} // namespace uq
