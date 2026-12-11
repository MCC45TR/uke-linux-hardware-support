// SPDX-License-Identifier: MIT
#include "audio-priorities.hpp"
#include <KLocalizedString>
#include <QCryptographicHash>
#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLockFile>
#include <QRegularExpression>
#include <QSaveFile>
#include <QSet>
#include <QStandardPaths>
#include <QtConcurrent/QtConcurrentRun>
#include <optional>

namespace uq {
namespace {
constexpr auto prefix = "# Uke Control audio priorities v1\n";
constexpr auto playbackKey = "uke.playback-fallback";
constexpr auto captureKey = "uke.capture-fallback";
constexpr auto playbackReturn = "uke.playback-return";
constexpr auto captureReturn = "uke.capture-return";
constexpr qsizetype maxBytes = 64 * 1024;
constexpr qsizetype maxDevices = 32;

struct Policy {
    QStringList playback;
    QStringList capture;
    int playbackDelay = 0;
    int captureDelay = 0;
    bool waitForIdle = false;
};

QString policyPath() {
    const auto directory = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
    return directory.isEmpty() ? QString{} : QDir(directory).filePath(
        QStringLiteral("wireplumber/wireplumber.conf.d/99-uke-audio-fallback.conf"));
}

QString digest(const QByteArray &bytes) {
    return QString::fromLatin1(QCryptographicHash::hash(bytes, QCryptographicHash::Sha256).toHex());
}

bool validList(const QStringList &names, bool capture) {
    static const QRegularExpression deviceName(QRegularExpression::anchoredPattern(
        QStringLiteral("[A-Za-z0-9_.:-]{1,256}")));
    if (names.size() > maxDevices) return false;
    QSet<QString> seen;
    for (const auto &name : names) {
        if (seen.contains(name) || name.startsWith('-') || (capture && name.endsWith(".monitor")) ||
            !deviceName.match(name).hasMatch()) return false;
        seen.insert(name);
    }
    return true;
}

bool valid(const Policy &policy) {
    return validList(policy.playback, false) && validList(policy.capture, true) &&
        policy.playbackDelay >= 0 && policy.playbackDelay <= 5000 &&
        policy.captureDelay >= 0 && policy.captureDelay <= 5000;
}

QByteArray encode(const Policy &policy) {
    const auto json = QJsonDocument(QJsonObject{
        {playbackKey, QJsonArray::fromStringList(policy.playback)},
        {captureKey, QJsonArray::fromStringList(policy.capture)},
        {playbackReturn, QJsonObject{{"delay-ms", policy.playbackDelay}}},
        {captureReturn, QJsonObject{{"delay-ms", policy.captureDelay}, {"wait-for-idle", policy.waitForIdle}}}
    }).toJson(QJsonDocument::Indented).trimmed();
    return QByteArray(prefix) + json.sliced(1, json.size() - 2).trimmed() + '\n';
}

QStringList names(const QJsonArray &json) {
    QStringList list;
    for (const auto &item : json) list << item.toString();
    return list;
}

std::optional<Policy> decode(const QByteArray &data) {
    if (!data.startsWith(prefix)) return std::nullopt;
    const auto body = data.sliced(QByteArrayView(prefix).size());
    const auto json = QJsonDocument::fromJson('{' + body + '}').object();
    const auto captureSettings = json.value(captureReturn).toObject();
    const Policy policy{
        names(json.value(playbackKey).toArray()), names(json.value(captureKey).toArray()),
        json.value(playbackReturn).toObject().value("delay-ms").toInt(),
        captureSettings.value("delay-ms").toInt(), captureSettings.value("wait-for-idle").toBool()
    };
    // A handmade file, an unknown key or a different format stays under the user's control.
    return valid(policy) && encode(policy) == data ? std::optional(policy) : std::nullopt;
}

QVariantMap result(const Policy &policy, const QByteArray &bytes) {
    return {{"known", true}, {"revision", digest(bytes)}, {"playback", policy.playback},
        {"capture", policy.capture}, {"playbackDelay", policy.playbackDelay},
        {"captureDelay", policy.captureDelay}, {"waitForIdle", policy.waitForIdle}};
}

QVariantMap refused(const QString &message) { return {{"message", message}}; }

QVariantMap load() {
    if (!QFileInfo(QStringLiteral("/usr/share/wireplumber/scripts/uke-playback-fallback.lua")).isFile())
        return refused(i18n("The installed Uke Control does not provide audio priorities."));
    const auto path = policyPath();
    if (path.isEmpty()) return refused(i18n("The user configuration directory is unavailable."));
    const QFileInfo info(path);
    if (info.isSymLink() || (info.exists() && !info.isFile()))
        return refused(i18n("The existing WirePlumber configuration is managed outside Uke Control."));
    if (!info.exists()) return result({}, {});
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return refused(i18n("The existing audio priorities could not be read."));
    const auto bytes = file.read(maxBytes + 1);
    const auto policy = bytes.size() <= maxBytes ? decode(bytes) : std::nullopt;
    if (!policy) return refused(i18n("The existing WirePlumber configuration is managed outside Uke Control."));
    return result(*policy, bytes);
}

QVariantMap write(const Policy &policy, const QString &revision) {
    const auto path = policyPath();
    if (path.isEmpty() || !QDir().mkpath(QFileInfo(path).absolutePath()))
        return refused(i18n("The user configuration directory could not be created."));
    QLockFile lock(path + QStringLiteral(".lock"));
    if (!lock.tryLock(0)) {
        auto state = load();
        state["message"] = i18n("Another window is saving the audio priorities.");
        return state;
    }
    auto previous = load();
    if (!previous.value("known").toBool()) return previous;
    if (previous.value("revision").toString() != revision) {
        previous["message"] = i18n("Audio priorities changed in another window. Review the current settings.");
        return previous;
    }
    if (!valid(policy)) {
        previous["message"] = i18n("Choose up to 32 different devices per list and delays from 0 to 5000 ms.");
        return previous;
    }

    const auto bytes = encode(policy);
    QSaveFile file(path);
    if (!file.open(QIODevice::WriteOnly) || !file.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner) ||
        file.write(bytes) != bytes.size() || !file.commit()) {
        previous["message"] = i18n("The audio priorities could not be saved.");
        return previous;
    }
    auto saved = result(policy, bytes);
    saved["message"] = i18n("Saved. The audio priorities take effect the next time you sign in.");
    return saved;
}
} // namespace

AudioPriorities::AudioPriorities(bool restricted, bool simulated)
    : restricted_(restricted), simulated_(simulated) {
    connect(&task_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        state_ = task_.result();
        emit changed();
    });
}

void AudioPriorities::start(QFuture<QVariantMap> job) {
    state_["busy"] = true;
    state_.remove("message");
    task_.setFuture(job);
    emit changed();
}

void AudioPriorities::reload() {
    if (!simulated_ && !state_.value("busy").toBool()) start(QtConcurrent::run(load));
}

void AudioPriorities::save(const QStringList &playback, const QStringList &capture,
                          int playbackDelay, int captureDelay, bool waitForIdle, const QString &revision) {
    if (restricted_ || simulated_ || state_.value("busy").toBool() || !state_.value("known").toBool()) return;
    start(QtConcurrent::run(write, Policy{playback, capture, playbackDelay, captureDelay, waitForIdle}, revision));
}
} // namespace uq
