// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "face-preview-wire.hpp"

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

QString framingMessage(FacePreviewFrame::Framing framing)
{
    switch (framing) {
    case FacePreviewFrame::Searching: return i18n("Look directly at the front camera.");
    case FacePreviewFrame::Multiple: return i18n("Make sure only your face is in view.");
    case FacePreviewFrame::Closer: return i18n("Move a little closer.");
    case FacePreviewFrame::Center: return i18n("Fit your face inside the guide. Move back if it is too close.");
    case FacePreviewFrame::Checking: return i18n("Face in view. Look straight at the camera in even light.");
    case FacePreviewFrame::HoldStill: return i18n("Hold still while your face is captured.");
    case FacePreviewFrame::Blink: return i18n("Close both eyes briefly, then open them.");
    case FacePreviewFrame::TurnLeft: return i18n("Turn your head a little to your left.");
    case FacePreviewFrame::TurnRight: return i18n("Turn your head a little to your right.");
    case FacePreviewFrame::LookForward: return i18n("Look straight at the camera again.");
    case FacePreviewFrame::Finishing: return i18n("Hold still for the final check.");
    case FacePreviewFrame::Dark: return i18n("Light your face from the front.");
    case FacePreviewFrame::Unclear: return i18n("Your face could not be verified. Hold the tablet steady and move it a little farther away.");
    case FacePreviewFrame::LookStraight: return i18n("Look straight into the camera with both eyes visible.");
    }
    return {};
}
}

void Settings::cancelFaceEnrollment()
{
    if (!faceUnlock_.value("guided").toBool() || !faceUnlock_.value("busy").toBool())
        return;
    faceUnlock_["cancelling"] = true;
    faceUnlock_.remove("preview");
    faceUnlock_["instructions"] = i18n("Stopping the camera…");
    faceUnlockJob_.closeWriteChannel();
    faceUnlockJob_.terminate();
    Q_EMIT faceUnlockChanged();
}

void Settings::runFaceUnlock(const QString &action)
{
    if (!topic_ || topic_->id != "face-unlock" || faceUnlock_.value("busy").toBool())
        return;
    const bool status = action == "status";
    const bool guided = action == "enroll";
    if (restricted_ || fixture_.enabled || !plasmaSession() || !QFileInfo(helper).isExecutable()) {
        faceUnlock_ = {{"available", false},
                       {"message", i18n("Face unlock requires the Uke face verification service and Plasma.")}};
        Q_EMIT faceUnlockChanged();
        return;
    }
    if (!status && !guided && action != "remove")
        return;

    auto &job = faceUnlockJob_;
    disconnect(&job, nullptr, this, nullptr);
    facePreviewBytes_.clear();
    faceUnlock_["busy"] = true;
    faceUnlock_["guided"] = guided;
    faceUnlock_["cancelling"] = false;
    faceUnlock_["accepted"] = 0;
    faceUnlock_["insideGuide"] = false;
    faceUnlock_.remove("message");
    faceUnlock_.remove("outcome");
    faceUnlock_.remove("preview");
    if (guided)
        faceUnlock_["instructions"] = i18n("Authenticate to start the front camera.");
    Q_EMIT faceUnlockChanged();

    job.setStandardErrorFile(QProcess::nullDevice());
    if (guided) {
        connect(&job, &QProcess::readyReadStandardOutput, this, [this] {
            const auto received = faceUnlockJob_.readAllStandardOutput();
            if (faceUnlock_.value("cancelling").toBool())
                return;
            facePreviewBytes_.append(received);
            const auto complete = facePreviewBytes_.size() / FacePreviewFrame::frameBytes;
            if (!complete)
                return;
            const auto latest = FacePreviewFrame::read(facePreviewBytes_.constData()
                + (complete - 1) * FacePreviewFrame::frameBytes);
            facePreviewBytes_.remove(0, complete * FacePreviewFrame::frameBytes);
            if (!latest) {
                cancelFaceEnrollment();
                return;
            }
            faceUnlock_["preview"] = latest->image;
            faceUnlock_["previewAspect"] = double(latest->image.width()) / latest->image.height();
            faceUnlock_["accepted"] = latest->accepted;
            faceUnlock_["insideGuide"] = latest->framing >= FacePreviewFrame::Checking
                && latest->framing != FacePreviewFrame::Dark;
            faceUnlock_["instructions"] = framingMessage(latest->framing);
            Q_EMIT faceUnlockChanged();
        });
    }
    const auto finish = [this, status, guided](int code) {
        if (!faceUnlock_.value("busy").toBool())
            return;
        const bool enrolled = code == 1;
        const bool removed = code == 3;
        const bool cancelled = faceUnlock_.value("cancelling").toBool() || code == 126;
        const auto lastInstruction = faceUnlock_.value("instructions").toString();
        facePreviewBytes_.clear();
        faceUnlock_["busy"] = false;
        faceUnlock_.remove("preview");
        faceUnlock_.remove("instructions");
        if (status)
            faceUnlock_["available"] = enrolled || code == 0;
        if (enrolled || removed || (status && code == 0))
            faceUnlock_["enrolled"] = enrolled;
        if (!status && (enrolled || removed)) {
            KConfig config(QStringLiteral("kscreenlockerrc"), KConfig::NoGlobals);
            auto authenticators = config.group(QStringLiteral("Authenticators"));
            authenticators.writeEntry(QStringLiteral("Face"), enrolled);
            if (!config.sync() || authenticators.readEntry(QStringLiteral("Face"), false) != enrolled) {
                faceUnlock_["outcome"] = QStringLiteral("error");
                faceUnlock_["message"] = i18n("The enrollment changed, but Plasma’s face setting could not be saved.");
            } else if (enrolled) {
                faceUnlock_["outcome"] = QStringLiteral("success");
                faceUnlock_["accepted"] = 5;
                faceUnlock_["message"] = i18n("Face saved. Choose Face on the next Plasma lock screen.");
            }
        } else if (cancelled) {
            faceUnlock_["outcome"] = QStringLiteral("cancelled");
            faceUnlock_["message"] = i18n("Face enrollment was cancelled.");
        } else if (guided) {
            faceUnlock_["outcome"] = QStringLiteral("error");
            if (code == 7)
                faceUnlock_["message"] = lastInstruction.isEmpty()
                    ? i18n("Enrollment timed out. Keep your face in the guide and follow each movement on screen.")
                    : i18n("Enrollment timed out. %1", lastInstruction);
            else if (code == 6)
                faceUnlock_["message"] = i18n("Face verification is busy. Try again in a moment.");
            else if (code == 4 || code == 127)
                faceUnlock_["message"] = i18n("Face enrollment was not authorized. Authenticate and try again.");
            else
                faceUnlock_["message"] = i18n("The front camera could not be used. Close any camera app and try again.");
        } else if (!status || (code != 0 && !enrolled)) {
            faceUnlock_["outcome"] = QStringLiteral("error");
            faceUnlock_["message"] = i18n("Face verification is unavailable for this session.");
        }
        Q_EMIT faceUnlockChanged();
    };
    connect(&job, &QProcess::finished, this, [finish](int code, QProcess::ExitStatus exit) {
        finish(exit == QProcess::NormalExit ? code : -1);
    });
    connect(&job, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart)
            finish(-1);
    });
    if (status)
        job.start(QString::fromLatin1(helper), {action});
    else
        job.start(QStringLiteral("/usr/bin/pkexec"), {QString::fromLatin1(helper),
                                                     guided ? QStringLiteral("enroll-quality") : action});
}

} // namespace uq
