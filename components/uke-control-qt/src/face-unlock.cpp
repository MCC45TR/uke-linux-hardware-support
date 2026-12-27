// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "face-preview-wire.hpp"
#include "face-light-settings.hpp"

#include <KConfig>
#include <KConfigGroup>
#include "config-sync.hpp"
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

QString framingFigure(FacePreviewFrame::Framing framing)
{
    switch (framing) {
    case FacePreviewFrame::Multiple: return QStringLiteral("solo");
    case FacePreviewFrame::Closer: return QStringLiteral("closer");
    case FacePreviewFrame::Center: return QStringLiteral("center");
    case FacePreviewFrame::Blink: return QStringLiteral("blink");
    case FacePreviewFrame::TurnLeft:
    case FacePreviewFrame::TurnRight: return QStringLiteral("turn");
    case FacePreviewFrame::Dark: return QStringLiteral("light");
    case FacePreviewFrame::HoldStill:
    case FacePreviewFrame::Finishing: return QStringLiteral("hold");
    default: return QStringLiteral("front");
    }
}

QString framingMessage(FacePreviewFrame::Framing framing)
{
    switch (framing) {
    case FacePreviewFrame::Searching: return i18n("Look directly at the front camera.");
    case FacePreviewFrame::Multiple: return i18n("Make sure only your face is in view.");
    case FacePreviewFrame::Closer: return i18n("Move a little closer.");
    case FacePreviewFrame::Center: return i18n("Keep both eyes, your nose and your mouth in view.");
    case FacePreviewFrame::Checking: return i18n("Face in view. Look straight at the camera in even light.");
    case FacePreviewFrame::HoldStill: return i18n("Hold still while your face is captured.");
    case FacePreviewFrame::Blink: return i18n("Close both eyes briefly, then open them.");
    case FacePreviewFrame::TurnLeft: return i18n("Turn your head a little to your left.");
    case FacePreviewFrame::TurnRight: return i18n("Turn your head a little to your right.");
    case FacePreviewFrame::LookForward: return i18n("Look straight at the camera again.");
    case FacePreviewFrame::Finishing: return i18n("Hold still for the final check.");
    case FacePreviewFrame::Dark: return i18n("Light your face from the front.");
    case FacePreviewFrame::Unclear: return i18n("Face detected. Keep looking at the camera while verification continues.");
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
    if (status)
        light::read(faceUnlock_);
    if (faceUnlock_.value("available").toBool() && (action == "light-on" || action == "light-off"
        || action == "boost-on" || action == "boost-off")) {
        const bool saved = light::save(action);
        light::read(faceUnlock_);
        faceUnlock_["outcome"] = saved ? QStringLiteral("success") : QStringLiteral("error");
        faceUnlock_["message"] = saved ? i18n("Face unlock setting saved.")
                                       : i18n("Could not save the lock screen light setting.");
        Q_EMIT faceUnlockChanged();
        return;
    }
    const bool mode = action == "require-motion" || action == "face-only";
    if (!status && (!faceUnlock_.value("available").toBool() || (!guided && !mode && action != "remove")))
        return;
    if (mode && !faceUnlock_.value("enrolled").toBool()) {
        // First setup stores the preference with the template, after authentication.
        faceUnlock_["requireMotion"] = action == "require-motion";
        Q_EMIT faceUnlockChanged();
        return;
    }
    const bool requireMotion = mode ? action == "require-motion" : faceUnlock_.value("requireMotion", true).toBool();

    auto &job = faceUnlockJob_;
    disconnect(&job, nullptr, this, nullptr);
    facePreviewBytes_.clear();
    faceUnlock_["busy"] = true;
    faceUnlock_["guided"] = guided;
    faceUnlock_["cancelling"] = false;
    faceUnlock_["accepted"] = 0;
    faceUnlock_["insideGuide"] = false;
    faceUnlock_.remove("figure");
    faceUnlock_.remove("turnRight");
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
                && latest->framing <= FacePreviewFrame::Finishing;
            faceUnlock_["instructions"] = framingMessage(latest->framing);
            faceUnlock_["figure"] = framingFigure(latest->framing);
            faceUnlock_["turnRight"] = latest->framing == FacePreviewFrame::TurnRight;
            Q_EMIT faceUnlockChanged();
        });
    }
    const auto finish = [this, status, guided, mode, requireMotion](int code) {
        if (!faceUnlock_.value("busy").toBool())
            return;
        // Core settings returns 1 for the original motion record, 9 for face only.
        // A mode update has its own success codes and never changes Plasma's selector.
        if (mode) {
            const bool saved = code == (requireMotion ? 10 : 9);
            faceUnlock_["busy"] = false;
            if (saved)
                faceUnlock_["requireMotion"] = requireMotion;
            faceUnlock_["outcome"] = saved ? QStringLiteral("success") : QStringLiteral("error");
            faceUnlock_["message"] = saved ? i18n("Face unlock setting saved.")
                                           : i18n("Could not change the movement setting. Authenticate and try again.");
            Q_EMIT faceUnlockChanged();
            return;
        }
        const bool enrolled = (code == 1 && (status || guided)) || (status && code == 9);
        const bool removed = !guided && !status && code == 3;
        // A status refresh during first setup should keep the user's unsaved choice.
        if (removed || (status && (code != 0 || faceUnlock_.value("enrolled").toBool()
                                   || !faceUnlock_.contains("requireMotion"))))
            faceUnlock_["requireMotion"] = code != 9;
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
            const bool lightSaved = !removed || !faceUnlock_.value("light").toBool() || light::save("light-off");
            light::read(faceUnlock_);
            KConfig config(QStringLiteral("kscreenlockerrc"), KConfig::NoGlobals);
            auto authenticators = config.group(QStringLiteral("Authenticators"));
            authenticators.writeEntry(QStringLiteral("Face"), enrolled);
            if (!uq::syncConfig(config) || !lightSaved || authenticators.readEntry(QStringLiteral("Face"), false) != enrolled) {
                faceUnlock_["outcome"] = QStringLiteral("error");
                faceUnlock_["message"] = i18n("The enrollment changed, but Plasma’s face setting could not be saved.");
            } else if (enrolled) {
                faceUnlock_["outcome"] = QStringLiteral("success");
                faceUnlock_["accepted"] = requireMotion ? 5 : 3;
                faceUnlock_["message"] = i18n("Face saved. Choose Face on the next Plasma lock screen.");
            }
        } else if (cancelled) {
            faceUnlock_["outcome"] = QStringLiteral("cancelled");
            faceUnlock_["message"] = i18n("Face enrollment was cancelled.");
        } else if (guided) {
            faceUnlock_["outcome"] = QStringLiteral("error");
            if (code == 7)
                faceUnlock_["message"] = lastInstruction.isEmpty()
                    ? i18n("Enrollment timed out. Keep your face in view.")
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
        job.start(QString::fromLatin1(helper), {QStringLiteral("settings")});
    else {
        const auto enroll = requireMotion ? QStringLiteral("enroll-quality") : QStringLiteral("enroll-face-only");
        job.start(QStringLiteral("/usr/bin/pkexec"), {QString::fromLatin1(helper), guided ? enroll : action});
    }
}

} // namespace uq
