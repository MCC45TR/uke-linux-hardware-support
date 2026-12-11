// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KLocalizedString>
#include <QCryptographicHash>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QLocale>
#include <QProcess>
#include <QRegularExpression>
#include <QSet>
#include <QStandardPaths>
#include <QtConcurrent/QtConcurrentRun>
#include <limits>
#include <optional>

namespace uq {
namespace {
bool isShaderProfileName(const QString &profile) {
    static const QRegularExpression profileName(QRegularExpression::anchoredPattern(
        QStringLiteral("[A-Za-z0-9][A-Za-z0-9._-]{0,126}")));
    return profileName.match(profile).hasMatch();
}

bool isFlatpakApp(const QString &app, const QString &branch) {
    static const QRegularExpression appPattern(QRegularExpression::anchoredPattern(
        QStringLiteral("[A-Za-z_][A-Za-z0-9_]*(\\.[A-Za-z_][A-Za-z0-9_]*)+\\.[A-Za-z_][A-Za-z0-9_-]*")));
    static const QRegularExpression branchPattern(QRegularExpression::anchoredPattern(
        QStringLiteral("[A-Za-z0-9._-]{1,255}")));
    return app.size() <= 255 && appPattern.match(app).hasMatch() &&
           branch != "." && branch != ".." && branchPattern.match(branch).hasMatch();
}

QVariantMap writeShortcut(const QString &target, const QString &profile, const QString &branch,
                          int mib, bool automatic) {
    if (mib < 1 || mib > 1024)
        return {{"message", i18n("Choose a cache size between 1 and 1024 MiB.")}};

    QStringList arguments{"--size-mib", QString::number(mib)};
    if (automatic) arguments << "--generation" << "auto";
    if (branch.isEmpty()) {
        if (!isShaderProfileName(profile))
            return {{"message", i18n("Choose a valid profile name.")}};
        const QFileInfo app(target);
        if (!app.isAbsolute() || !app.isFile() || !app.isExecutable() ||
            target.contains(QRegularExpression(QStringLiteral("[\\x00-\\x1f\\x7f]"))))
            return {{"message", i18n("Choose an executable file.")}};
        arguments << "shortcut" << "native" << profile << "--" << target;
    } else {
        if (!isFlatpakApp(target, branch))
            return {{"message", i18n("Choose an installed Flatpak application and branch.")}};
        arguments << "--branch" << branch << "shortcut" << "flatpak" << target << "--";
    }
    QProcess process;
    process.setStandardErrorFile(QProcess::nullDevice());
    process.start(QStringLiteral("/usr/bin/uke-shader-cache"), arguments);
    if (!process.waitForStarted(1500))
        return {{"message", i18n("The Mesa cache helper could not be started.")}};
    if (!process.waitForFinished(5000)) {
        process.kill();
        process.waitForFinished(500);
        return {{"message", i18n("The Mesa cache helper did not finish. Check the Applications menu before retrying.")}};
    }
    if (process.exitStatus() != QProcess::NormalExit || process.exitCode() != 0) {
        return {{"message", branch.isEmpty()
            ? i18n("The shortcut could not be created. Check whether the profile name is already in use.")
            : i18n("The shortcut could not be created. Refresh the Flatpak list and check the Applications menu.")}};
    }

    const auto written = process.readAllStandardOutput();
    if (!written.endsWith('\n') || written.count('\n') != 1 || written.size() > 4097)
        return {{"message", i18n("The shortcut could not be verified.")}};
    const QFileInfo shortcut(QFile::decodeName(written.chopped(1)));
    if (!shortcut.isAbsolute() || !shortcut.isFile() || shortcut.isSymLink() ||
        shortcut.dir().absolutePath() != QDir::cleanPath(QStandardPaths::writableLocation(QStandardPaths::ApplicationsLocation)) ||
        !shortcut.fileName().startsWith("org.senemos.uke.ShaderCache.") || shortcut.suffix() != "desktop")
        return {{"message", i18n("The shortcut could not be verified.")}};

    return {{"saved", true}, {"message", i18n("Shortcut added to the Applications menu.")}};
}

std::optional<QByteArray> boundedOutput(const QString &program, const QStringList &arguments, int timeout) {
    constexpr qsizetype maxOutput = 64 * 1024;
    QProcess process;
    process.setStandardErrorFile(QProcess::nullDevice());
    process.start(program, arguments);
    if (!process.waitForStarted(1500))
        return std::nullopt;

    QElapsedTimer elapsed;
    elapsed.start();
    QByteArray output;
    for (;;) {
        if (process.bytesAvailable() > maxOutput - output.size())
            break;
        output += process.readAllStandardOutput();
        if (process.state() == QProcess::NotRunning) {
            if (process.exitStatus() == QProcess::NormalExit && process.exitCode() == 0)
                return output;
            return std::nullopt;
        }
        const auto remaining = timeout - elapsed.elapsed();
        if (remaining <= 0)
            break;
        process.waitForReadyRead(static_cast<int>(remaining));
    }
    process.kill();
    process.waitForFinished(500);
    return std::nullopt;
}

QVariantMap readFlatpakApps() {
    constexpr auto flatpak = "/usr/bin/flatpak";
    if (!QFileInfo(QString::fromLatin1(flatpak)).isExecutable())
        return {{"message", i18n("Install Flatpak to create shortcuts for its applications.")}};

    const auto output = boundedOutput(QString::fromLatin1(flatpak),
        {"list", "--app", "--columns=application:full,branch:full"}, 5000);
    if (!output)
        return {{"message", i18n("Could not list installed Flatpak applications.")}};
    QVariantList applications;
    QSet<QString> seen;
    for (const auto &line : output->split('\n')) {
        const auto columns = line.split('\t');
        if (columns.size() != 2)
            continue;
        const auto app = QString::fromLatin1(columns[0]);
        const auto branch = QString::fromLatin1(columns[1]);
        const auto ref = app + '/' + branch;
        if (!isFlatpakApp(app, branch) || seen.contains(ref))
            continue;
        seen.insert(ref);
        applications.append(QVariantMap{{"app", app}, {"branch", branch}, {"ref", ref},
                                        {"title", i18n("%1 (%2)", app, branch)}});
    }
    if (applications.isEmpty())
        return {{"message", i18n("No installed Flatpak applications found.")}};
    return {{"applications", applications}};
}

QVariantMap launchColdFlatpak(const QString &app, const QString &branch, int mib) {
    const QString flatpak = QStringLiteral("/usr/bin/flatpak");
    if (!boundedOutput(flatpak, {"info", "--show-ref", "--", app, branch}, 5000))
        return {{"message", i18n("The selected Flatpak branch is unavailable. Refresh the application list.")}};

    const auto running = boundedOutput(flatpak, {"ps", "--columns=application:full"}, 5000);
    if (!running)
        return {{"message", i18n("Could not check for an open copy of the Flatpak application.")}};
    if (running->split('\n').contains(app.toLatin1()))
        return {{"message", i18n("Close the running application before launching it with a fresh cache.")}};

    QProcess launcher;
    launcher.setProgram(QStringLiteral("/usr/bin/uke-shader-cache"));
    launcher.setArguments({"--cold", "--branch", branch, "--size-mib", QString::number(mib), "flatpak", app, "--"});
    launcher.setStandardInputFile(QProcess::nullDevice());
    launcher.setStandardOutputFile(QProcess::nullDevice());
    launcher.setStandardErrorFile(QProcess::nullDevice());
    if (!launcher.startDetached())
        return {{"message", i18n("The Mesa cache helper could not be started.")}};
    return {{"message", i18n("Requested a fresh-cache launch of %1 (%2).", app, branch)}};
}

QByteArray readRetention(const QString &profile, const QString &branch, int keep, bool apply) {
    QStringList arguments;
    if (!branch.isEmpty())
        arguments << "--branch" << branch;
    arguments << "prune-generations" << (branch.isEmpty() ? "native" : "flatpak") << profile << QString::number(keep);
    if (apply)
        arguments << "--apply";
    return boundedOutput(QStringLiteral("/usr/bin/uke-shader-cache"), arguments, 30000).value_or(QByteArray());
}

struct RetentionTotals {
    int affected = 0;
    int skipped = 0;
    qint64 bytes = 0;
};

std::optional<RetentionTotals> parseRetention(const QByteArray &output, bool flatpak, bool apply) {
    const auto lines = output.split('\n');
    if (lines.size() < 2 || lines.front() != "action\tallocated_bytes\tgeneration" || !lines.back().isEmpty())
        return std::nullopt;

    static const QRegularExpression nativeGeneration(QStringLiteral("\\Amesa-rpm-[0-9a-f]{64}\\z"));
    static const QRegularExpression flatpakGeneration(QStringLiteral("\\Aflatpak-stack-[0-9a-f]{64}\\z"));
    const auto &generation = flatpak ? flatpakGeneration : nativeGeneration;
    RetentionTotals totals;
    QSet<QByteArray> labels;
    for (qsizetype index = 1; index < lines.size() - 1; ++index) {
        const auto fields = lines[index].split('\t');
        if (fields.size() != 3 || !generation.match(QString::fromLatin1(fields[2])).hasMatch() || labels.contains(fields[2]))
            return std::nullopt;
        labels.insert(fields[2]);
        const auto &action = fields[0];
        if (action == (apply ? "removed" : "candidate")) {
            bool valid = false;
            const qint64 bytes = fields[1].toLongLong(&valid);
            if (!valid || bytes < 0 || bytes > std::numeric_limits<qint64>::max() - totals.bytes)
                return std::nullopt;
            totals.bytes += bytes;
            ++totals.affected;
        } else if (action == "skip-mount" || action == "skip-unreadable" ||
                   (apply && (action == "skip-busy" || action == "skip-changed"))) {
            ++totals.skipped;
        } else if (action != "keep-current" && action != "keep-recent") {
            return std::nullopt;
        }
    }
    return totals;
}

QVariantMap shaderRetentionResult(const QString &profile, const QString &branch, int keep, const QByteArray &expected) {
    const bool apply = !expected.isEmpty();
    const bool flatpak = !branch.isEmpty();
    const auto preview = readRetention(profile, branch, keep, false);
    const auto planned = parseRetention(preview, flatpak, false);
    if (!planned)
        return {{"failed", true}, {"message", i18n("The old Mesa cache generations could not be previewed.")}};
    const auto plan = QCryptographicHash::hash(preview, QCryptographicHash::Sha256);
    if (apply && plan != expected)
        return {{"failed", true}, {"message", i18n("The caches changed. Preview the retention rule again.")}};

    const auto report = apply ? parseRetention(readRetention(profile, branch, keep, true), flatpak, true) : planned;
    if (!report)
        return {{"failed", true}, {"message", i18n("Cache cleanup did not complete. Preview the remaining caches.")}};

    const auto size = QLocale().formattedDataSize(report->bytes);
    QString message;
    if (report->affected == 0) {
        message = apply ? i18n("No cache generations were cleared.") : i18n("No old cache generations are eligible.");
    } else if (apply) {
        message = i18np("Cleared %1 old cache generation.", "Cleared %1 old cache generations.", report->affected)
            + " " + i18n("Freed %1.", size);
    } else {
        message = i18np("%1 old cache generation can be cleared.", "%1 old cache generations can be cleared.", report->affected)
            + " " + i18n("This would free about %1.", size);
    }
    if (report->skipped > 0)
        message += " " + i18np("Skipped %1 unavailable cache generation.", "Skipped %1 unavailable cache generations.", report->skipped);

    return {{"message", message}, {"canApply", !apply && report->affected > 0},
            {"plan", apply ? QByteArray() : plan}};
}
}

void Settings::startShaderShortcut(const QString &target, const QString &profile, const QString &branch,
                                   int mib, bool automatic) {
    if (!topic_ || topic_->id != "profiles" || restricted_ || fixture_.enabled || shaderShortcut_.value("busy").toBool())
        return;

    connect(&shaderShortcutJob_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        shaderShortcut_ = shaderShortcutJob_.result();
        emit shaderShortcutChanged();
    }, Qt::SingleShotConnection);
    shaderShortcut_ = {{"busy", true}};
    shaderShortcutJob_.setFuture(QtConcurrent::run(writeShortcut, target, profile, branch, mib, automatic));
    emit shaderShortcutChanged();
}

void Settings::createShaderShortcut(const QString &executable, const QString &profile, int mib, bool automatic) {
    startShaderShortcut(executable, profile, {}, mib, automatic);
}

void Settings::createFlatpakShaderShortcut(const QString &app, const QString &branch, int mib, bool automatic) {
    if (!branch.isEmpty() && !shaderFlatpaks_.value("busy").toBool())
        startShaderShortcut(app, {}, branch, mib, automatic);
}

void Settings::launchFlatpakWithFreshCache(const QString &app, const QString &branch, int mib) {
    if (!topic_ || topic_->id != "profiles" || restricted_ || fixture_.enabled ||
        flatpakColdLaunch_.value("busy").toBool() || shaderFlatpaks_.value("busy").toBool() ||
        !isFlatpakApp(app, branch) || mib < 1 || mib > 1024)
        return;

    const QString ref = app + '/' + branch;
    flatpakColdLaunch_ = {{"busy", true}, {"ref", ref}};
    connect(&flatpakColdLaunchJob_, &QFutureWatcher<QVariantMap>::finished, this, [this, ref] {
        flatpakColdLaunch_ = flatpakColdLaunchJob_.result();
        flatpakColdLaunch_.insert("ref", ref);
        emit flatpakColdLaunchChanged();
    }, Qt::SingleShotConnection);
    flatpakColdLaunchJob_.setFuture(QtConcurrent::run(launchColdFlatpak, app, branch, mib));
    emit flatpakColdLaunchChanged();
}

void Settings::refreshShaderFlatpaks() {
    if (!topic_ || topic_->id != "profiles" || restricted_ || fixture_.enabled ||
        shaderFlatpaks_.value("busy").toBool())
        return;

    connect(&shaderFlatpaksJob_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        shaderFlatpaks_ = shaderFlatpaksJob_.result();
        emit shaderFlatpaksChanged();
    }, Qt::SingleShotConnection);
    shaderFlatpaks_ = {{"busy", true}};
    shaderFlatpaksJob_.setFuture(QtConcurrent::run(readFlatpakApps));
    emit shaderFlatpaksChanged();
}

void Settings::requestShaderRetention(const QString &profile, const QString &branch, int keep, bool apply) {
    if (!topic_ || topic_->id != "profiles" || restricted_ || fixture_.enabled || shaderRetention_.value("busy").toBool()
        || keep < 0 || keep > 99)
        return;
    if (branch.isEmpty() ? !isShaderProfileName(profile)
                         : !isFlatpakApp(profile, branch) || shaderFlatpaks_.value("busy").toBool())
        return;

    QByteArray expected;
    if (apply) {
        if (!shaderRetention_.value("canApply").toBool() || shaderRetention_.value("profile").toString() != profile
            || shaderRetention_.value("branch").toString() != branch || shaderRetention_.value("keep").toInt() != keep)
            return;
        expected = shaderRetention_.value("plan").toByteArray();
        if (expected.isEmpty())
            return;
    }

    shaderRetention_ = {{"busy", true}, {"profile", profile}, {"branch", branch}, {"keep", keep}};
    connect(&shaderRetentionJob_, &QFutureWatcher<QVariantMap>::finished, this, [this, profile, branch, keep] {
        shaderRetention_ = shaderRetentionJob_.result();
        shaderRetention_.insert("profile", profile);
        shaderRetention_.insert("branch", branch);
        shaderRetention_.insert("keep", keep);
        emit shaderRetentionChanged();
    }, Qt::SingleShotConnection);
    shaderRetentionJob_.setFuture(QtConcurrent::run(shaderRetentionResult, profile, branch, keep, expected));
    emit shaderRetentionChanged();
}
}
