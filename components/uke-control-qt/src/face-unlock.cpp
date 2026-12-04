// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KConfig>
#include <KConfigGroup>
#include <KLocalizedString>
#include <QFileInfo>
#include <QProcess>

namespace uq {
namespace {
constexpr auto helper = "/usr/libexec/uke-control/face-unlock";

bool plasmaSession()
{
    return QString::fromLatin1(qgetenv("XDG_CURRENT_DESKTOP"))
        .split(QLatin1Char(':')).contains(QStringLiteral("KDE"), Qt::CaseInsensitive);
}
}

void Settings::runFaceUnlock(const QString &action)
{
    if (!topic_ || topic_->id != "face-unlock" || faceUnlock_.value("busy").toBool())
        return;
    const bool status = action == "status";
    if (!status && (restricted_ || fixture_.enabled || (action != "enroll" && action != "remove")))
        return;
    if (restricted_ || fixture_.enabled || !plasmaSession() || !QFileInfo(helper).isExecutable()) {
        faceUnlock_ = {{"available", false},
                       {"message", i18n("Face unlock requires the Uke face verification service and Plasma.")}};
        Q_EMIT faceUnlockChanged();
        return;
    }

    faceUnlock_.insert("busy", true);
    faceUnlock_.remove("message");
    Q_EMIT faceUnlockChanged();
    auto *job = new QProcess(this);
    job->setStandardInputFile(QProcess::nullDevice());
    job->setStandardErrorFile(QProcess::nullDevice());
    job->setStandardOutputFile(QProcess::nullDevice());

    const auto finish = [this, job, status](int code) {
        job->deleteLater();
        const bool enrolled = code == 1;
        const bool removed = code == 3;
        faceUnlock_.insert("busy", false);
        if (status)
            faceUnlock_.insert("available", enrolled || code == 0);
        if (enrolled || removed || (status && code == 0))
            faceUnlock_.insert("enrolled", enrolled);
        if (!status && (enrolled || removed)) {
            KConfig config(QStringLiteral("kscreenlockerrc"), KConfig::NoGlobals);
            auto authenticators = config.group(QStringLiteral("Authenticators"));
            authenticators.writeEntry(QStringLiteral("Face"), enrolled);
            if (!config.sync() || authenticators.readEntry(QStringLiteral("Face"), false) != enrolled) {
                faceUnlock_.insert("message", i18n("The enrollment changed, but Plasma’s face setting could not be saved."));
            } else if (enrolled) {
                faceUnlock_.insert("message", i18n("Face saved. Choose Face on the next Plasma lock screen."));
            }
        } else if (code == 7) {
            faceUnlock_.insert("message", i18n("The camera could not verify one live face. Face the camera in even light and try again."));
        } else if (code == 6) {
            faceUnlock_.insert("message", i18n("Face verification is busy. Try again in a moment."));
        } else if (code == 126) {
            faceUnlock_.insert("message", i18n("Face enrollment was cancelled."));
        } else if (!status || (code != 0 && !enrolled)) {
            faceUnlock_.insert("message", i18n("Face verification is unavailable for this session."));
        }
        Q_EMIT faceUnlockChanged();
    };
    connect(job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus exit) {
        finish(exit == QProcess::NormalExit ? code : -1);
    });
    connect(job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart)
            finish(-1);
    });
    if (status)
        job->start(QString::fromLatin1(helper), {action});
    else
        job->start(QStringLiteral("/usr/bin/pkexec"), {QString::fromLatin1(helper), action});
}

} // namespace uq
