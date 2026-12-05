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

QString audioLabel(QString label) {
    label = label.simplified().left(160);
    return label.replace('<', QChar(0x2039)).replace('>', QChar(0x203a));
}

std::optional<QVariantList> playbackStreams(const QString &server) {
    const auto raw = pulseCommand(server, {"--format=json", "list", "sink-inputs"});
    if (!raw) return std::nullopt;
    const auto streams = QJsonDocument::fromJson(*raw);
    if (!streams.isArray()) return std::nullopt;

    QVariantList result;
    for (const auto &entry : streams.array()) {
        const auto stream = entry.toObject();
        const auto props = stream.value("properties").toObject();
        const auto index = stream.value("index").toInteger(-1);
        const auto sink = stream.value("sink").toInteger(-1);
        const auto serialValue = props.value("object.serial");
        const auto serial = serialValue.isString() ? serialValue.toString()
            : QString::number(serialValue.toInteger(-1));
        bool validSerial = false;
        const auto objectSerial = serial.toULongLong(&validSerial);
        if (!validSerial || !objectSerial || serial.startsWith('-') || index < 0 || sink < 0
            || index > std::numeric_limits<uint>::max() || sink > std::numeric_limits<uint>::max())
            continue;
        const auto application = audioLabel(props.value("application.name").toString());
        const auto media = audioLabel(props.value("media.name").toString());
        const auto label = application.isEmpty() ? media : application;
        result.push_back(QVariantMap{{"index", static_cast<uint>(index)}, {"serial", serial},
            {"sink", static_cast<uint>(sink)}, {"label", label.isEmpty() ? i18n("Playback stream %1", index) : label},
            {"detail", label == media ? QString{} : media}});
    }
    return result;
}

QVariantMap probe(const QString &server, AudioOutputs::Mode mode) {
    const bool input = mode == AudioOutputs::Inputs;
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
        const auto label = audioLabel(sink.value("description").toString());
        outputs.push_back(QVariantMap{
            {"name", name}, {"index", static_cast<uint>(index)}, {"label", label.isEmpty() || label == "(null)" ? name : label},
            {"available", available(sink)}, {"current", name == current}
        });
    }
    std::sort(outputs.begin(), outputs.end(), [](const QVariant &a, const QVariant &b) {
        return a.toMap().value("label").toString().localeAwareCompare(b.toMap().value("label").toString()) < 0;
    });
    QVariantMap result{{"known", true}, {"outputs", outputs}, {"current", current}};
    if (mode == AudioOutputs::Playback) {
        const auto streams = playbackStreams(server);
        if (!streams) return {{"message", i18n("The local playback streams could not be read.")}};
        result["streams"] = *streams;
    }
    return result;
}

bool selectable(const QVariantMap &state, const QString &name, uint index) {
    const auto outputs = state.value("outputs").toList();
    return std::any_of(outputs.cbegin(), outputs.cend(), [&](const QVariant &entry) {
        const auto output = entry.toMap();
        return output.value("name") == name && output.value("index").toUInt() == index
            && output.value("available").toBool();
    });
}

QVariantMap playbackStream(const QVariantMap &state, uint index, const QString &serial) {
    const auto streams = state.value("streams").toList();
    for (const auto &entry : streams) {
        const auto stream = entry.toMap();
        if (stream.value("index").toUInt() == index && stream.value("serial").toString() == serial)
            return stream;
    }
    return {};
}

QVariantMap route(const QString &server, AudioOutputs::Mode mode, const QString &name,
                  uint index, uint stream, const QString &serial) {
    auto before = probe(server, mode);
    if (name.isEmpty()) return before;
    if (!selectable(before, name, index)) {
        before["message"] = i18n("That audio device is no longer available.");
        return before;
    }
    if (mode == AudioOutputs::Playback) {
        const auto currentStream = playbackStream(before, stream, serial);
        if (currentStream.isEmpty()) {
            before["message"] = i18n("That playback stream has already ended.");
            return before;
        }
        if (currentStream.value("sink").toUInt() == index) return before;
        const auto moved = pulseCommand(server, {"move-sink-input", QString::number(stream), QString::number(index)});
        auto after = probe(server, mode);
        const auto updatedStream = playbackStream(after, stream, serial);
        if (!moved || updatedStream.isEmpty() || updatedStream.value("sink").toUInt() != index)
            after["message"] = i18n("The audio service did not confirm the playback move.");
        return after;
    }
    const auto changed = pulseCommand(server, {mode == AudioOutputs::Inputs ? "set-default-source" : "set-default-sink", name});
    auto after = probe(server, mode);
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
            QStringLiteral("^Event '(?:new|remove|change)' on (sink-input|sink|source|server)(?: |$)"));
        while (events_.canReadLine()) {
            const auto line = events_.readLine();
            const auto match = event.match(QString::fromUtf8(line));
            if (active_ && match.hasMatch() && (mode_ == Playback || match.captured(1) != "sink-input")
                && !debounce_.isActive())
                debounce_.start();
        }
    });
    connect(&events_, &QProcess::finished, this, [this] {
        if (active_ && restartingSubscription_) subscribe();
    });
    connect(&request_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        inFlight_ = false;
        if (!active_) return;
        if (mode_ == requestedMode_) {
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

void AudioOutputs::setMode(int mode) {
    if (mode < Outputs || mode > Playback || mode_ == mode) return;
    mode_ = static_cast<Mode>(mode);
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
    if (!active_ || restricted_ || simulated_ || inFlight_ || mode_ == Playback || state_.value("current") == sink
        || !selectable(state_, sink, index))
        return;
    request(sink, index);
}

void AudioOutputs::movePlayback(uint stream, const QString &serial, const QString &sink, uint index) {
    if (!active_ || restricted_ || simulated_ || inFlight_ || mode_ != Playback
        || playbackStream(state_, stream, serial).isEmpty() || !selectable(state_, sink, index))
        return;
    request(sink, index, stream, serial);
}

void AudioOutputs::request(const QString &sink, uint index, uint stream, const QString &serial) {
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
    requestedMode_ = mode_;
    request_.setFuture(QtConcurrent::run(route, server, requestedMode_, sink, index, stream, serial));
    emit changed();
}
}
