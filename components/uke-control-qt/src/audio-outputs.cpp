// SPDX-License-Identifier: MIT
#include "audio-outputs.hpp"
#include <KLocalizedString>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStandardPaths>
#include <QRegularExpression>
#include <QtConcurrent/QtConcurrentRun>
#include <algorithm>
#include <limits>
#include <optional>

namespace uq {
namespace {
const auto pactl = QStringLiteral("/usr/bin/pactl");

QString audioServer() {
    const auto runtime = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
    return runtime.startsWith('/') ? "unix:" + runtime + "/pulse/native" : QString{};
}

QProcessEnvironment pulseEnvironment() {
    auto environment = QProcessEnvironment::systemEnvironment();
    // pactl translates port states even in JSON output.
    environment.insert("LC_ALL", "C");
    return environment;
}

std::optional<QByteArray> pulseCommand(const QString &server, const QStringList &args) {
    QProcess process;
    process.setProcessEnvironment(pulseEnvironment());
    process.setStandardErrorFile(QProcess::nullDevice());
    process.start(pactl, QStringList{"--server=" + server} + args);
    if (!process.waitForStarted(750)) return std::nullopt;
    if (!process.waitForFinished(1500)) {
        process.kill();
        process.waitForFinished(500);
        return std::nullopt;
    }
    if (process.exitStatus() != QProcess::NormalExit || process.exitCode() != 0) return std::nullopt;
    auto result = process.readAllStandardOutput();
    if (result.size() > 1024 * 1024) return std::nullopt;
    return result;
}

bool available(const QJsonObject &sink) {
    const auto activePort = sink.value("active_port").toString();
    if (activePort.isEmpty()) return true;
    for (const auto &entry : sink.value("ports").toArray()) {
        const auto port = entry.toObject();
        if (port.value("name") != activePort) continue;
        const auto state = port.value("availability").toString();
        return state == "available" || state == "availability unknown";
    }
    return false;
}

bool isCaptureDevice(const QJsonObject &source) {
    const auto monitor = source.value("monitor_source");
    return monitor.isString() && monitor.toString().isEmpty()
        && source.value("properties").toObject().value("device.class") != "monitor";
}

QVariantMap probe(const QString &server, bool input) {
    const auto rawDevices = pulseCommand(server, {"--format=json", "list", input ? "sources" : "sinks"});
    const auto rawInfo = pulseCommand(server, {"--format=json", "info"});
    if (!rawDevices || !rawInfo)
        return {{"message", i18n("The local PipeWire audio service could not be read.")}};
    const auto devices = QJsonDocument::fromJson(*rawDevices);
    const auto info = QJsonDocument::fromJson(*rawInfo).object();
    const auto defaultDevice = info.value(input ? "default_source_name" : "default_sink_name");
    if (!devices.isArray() || !defaultDevice.isString())
        return {{"message", i18n("The local audio service returned incomplete device information.")}};

    const auto current = defaultDevice.toString();
    static const QRegularExpression sinkName(QRegularExpression::anchoredPattern(
        QStringLiteral("[a-zA-Z0-9_.:-]{1,256}")));
    QVariantList outputs;
    for (const auto &entry : devices.array()) {
        const auto sink = entry.toObject();
        if (input && !isCaptureDevice(sink)) continue;
        const auto name = sink.value("name").toString();
        const auto index = sink.value("index").toInteger(-1);
        if (!sinkName.match(name).hasMatch() || name.startsWith('-') || index < 0 || index > std::numeric_limits<uint>::max())
            continue;
        auto label = sink.value("description").toString().simplified().left(160);
        label.replace('<', QChar(0x2039)).replace('>', QChar(0x203a));
        outputs.push_back(QVariantMap{
            {"name", name}, {"index", static_cast<uint>(index)}, {"label", label.isEmpty() || label == "(null)" ? name : label},
            {"available", available(sink)}, {"current", name == current}
        });
    }
    std::sort(outputs.begin(), outputs.end(), [](const QVariant &a, const QVariant &b) {
        return a.toMap().value("label").toString().localeAwareCompare(b.toMap().value("label").toString()) < 0;
    });
    return {{"known", true}, {"outputs", outputs}, {"current", current}};
}

bool selectable(const QVariantMap &state, const QString &name, uint index) {
    const auto outputs = state.value("outputs").toList();
    return std::any_of(outputs.cbegin(), outputs.cend(), [&](const QVariant &entry) {
        const auto output = entry.toMap();
        return output.value("name") == name && output.value("index").toUInt() == index
            && output.value("available").toBool();
    });
}

QVariantMap route(const QString &server, bool input, const QString &name, uint index) {
    auto before = probe(server, input);
    if (name.isEmpty()) return before;
    if (!selectable(before, name, index)) {
        before["message"] = i18n("That audio device is no longer available.");
        return before;
    }
    const auto changed = pulseCommand(server, {input ? "set-default-source" : "set-default-sink", name});
    auto after = probe(server, input);
    if (!changed || after.value("current") != name)
        after["message"] = i18n("The audio service did not confirm the selected device.");
    return after;
}
}

AudioOutputs::AudioOutputs(bool restricted, bool simulated)
    : restricted_(restricted), simulated_(simulated) {
    debounce_.setSingleShot(true);
    debounce_.setInterval(175);
    connect(&debounce_, &QTimer::timeout, this, [this] { request(); });
    connect(&events_, &QProcess::readyReadStandardOutput, this, [this] {
        static const auto event = QRegularExpression(
            QStringLiteral("^Event '(?:new|remove|change)' on (?:sink|source|server)(?: |$)"));
        while (events_.canReadLine()) {
            const auto line = events_.readLine();
            if (active_ && event.match(QString::fromUtf8(line)).hasMatch() && !debounce_.isActive())
                debounce_.start();
        }
    });
    connect(&events_, &QProcess::finished, this, [this] {
        if (active_ && restartingSubscription_) subscribe();
    });
    connect(&request_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        inFlight_ = false;
        if (!active_) return;
        if (input_ == requestedInput_) {
            state_ = request_.result();
            emit changed();
        }
        if (dirty_) {
            dirty_ = false;
            request();
        }
    });
}

void AudioOutputs::setActive(bool active) {
    if (active_ == active) return;
    active_ = active;
    if (active_) {
        refresh();
    } else {
        debounce_.stop();
        dirty_ = false;
        if (events_.state() != QProcess::NotRunning) {
            restartingSubscription_ = true;
            events_.kill();
        }
        state_.clear();
    }
}

void AudioOutputs::setInputMode(bool input) {
    if (input_ == input) return;
    input_ = input;
    state_.clear();
    emit changed();
    request();
}

void AudioOutputs::subscribe() {
    const auto server = audioServer();
    if (simulated_ || server.isEmpty() || events_.state() != QProcess::NotRunning) return;
    restartingSubscription_ = false;
    events_.setProcessEnvironment(pulseEnvironment());
    events_.setStandardErrorFile(QProcess::nullDevice());
    events_.start(pactl, {"--server=" + server, "subscribe"});
}

void AudioOutputs::refresh() {
    if (!active_ || simulated_) return;
    subscribe();
    request();
}

void AudioOutputs::choose(const QString &sink, uint index) {
    if (!active_ || restricted_ || simulated_ || inFlight_ || state_.value("current") == sink
        || !selectable(state_, sink, index))
        return;
    request(sink, index);
}

void AudioOutputs::request(const QString &sink, uint index) {
    if (!active_ || simulated_) return;
    if (inFlight_) {
        dirty_ = true;
        return;
    }
    const auto server = audioServer();
    if (server.isEmpty()) {
        state_ = {{"message", i18n("The local user audio socket is unavailable.")}};
        emit changed();
        return;
    }
    inFlight_ = true;
    state_["busy"] = true;
    state_.remove("message");
    requestedInput_ = input_;
    request_.setFuture(QtConcurrent::run(route, server, requestedInput_, sink, index));
    emit changed();
}
}
