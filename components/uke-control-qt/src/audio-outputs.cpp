// SPDX-License-Identifier: MIT
#include "audio-outputs.hpp"
#include <KLocalizedString>
#include <QDir>
#include <QFile>
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStandardPaths>
#include <QRegularExpression>
#include <QSet>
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

bool externalAudioPort(const QJsonObject &sink) {
    const auto active = sink.value("active_port").toString();
    if (active.isEmpty()) return false;
    for (const auto &entry : sink.value("ports").toArray()) {
        const auto port = entry.toObject();
        if (port.value("name") == active)
            return port.value("type") == "HDMI" || port.value("type") == "DisplayPort";
    }
    return false;
}

QString eldList(const QByteArray &field) {
    static const QRegularExpression maskedList(QRegularExpression::anchoredPattern(
        QStringLiteral("\\[0x[0-9a-fA-F]{1,8}\\] ([0-9]{1,6}(?: [0-9]{1,6}){0,15})")));
    const auto match = maskedList.match(QString::fromLatin1(field.simplified()));
    if (!match.hasMatch()) return {};
    return match.captured(1).replace(QLatin1Char(' '), QStringLiteral(", "));
}

QVariantMap receiverAudio(const QByteArray &data, const QString &key) {
    if (data.size() > 8192 || data.contains('\0')) return {};
    QHash<QByteArray, QByteArray> fields;
    for (const auto &line : data.split('\n')) {
        const auto tab = line.indexOf('\t');
        if (tab <= 0) continue;
        const auto name = line.left(tab);
        if (fields.contains(name)) return {};
        fields.insert(name, line.sliced(tab + 1).trimmed());
    }
    // HDA publishes validity flags. ASoC exports the parsed ELD itself.
    if (fields.value("monitor_present", "1") != "1" || fields.value("eld_valid", "1") != "1")
        return {};
    const auto transport = fields.value("connection_type");
    if ((transport != "DisplayPort" && transport != "HDMI") || fields.value("eld_version").isEmpty())
        return {};

    bool valid = false;
    const auto count = fields.value("sad_count").toUInt(&valid);
    if (!valid || count > 16) return {};
    const auto monitor = audioLabel(QString::fromUtf8(fields.value("monitor_name")));
    QVariantList rows;
    if (!monitor.isEmpty()) rows.append(QVariantMap{{"title", i18n("Receiver")}, {"value", monitor}});
    const auto receiverRows = rows.size();
    for (uint index = 0; index < count; ++index) {
        const auto prefix = "sad" + QByteArray::number(index);
        const auto coding = fields.value(prefix + "_coding_type");
        const auto closing = coding.indexOf(']');
        const auto format = closing > 0 && coding.startsWith("[0x")
            ? audioLabel(QString::fromLatin1(coding.sliced(closing + 1))) : QString{};
        const auto channels = fields.value(prefix + "_channels").toUInt(&valid);
        if (format.isEmpty() || !valid || channels < 1 || channels > 32) continue;
        QStringList detail{i18np("%1 channel", "%1 channels", channels)};
        const auto rates = eldList(fields.value(prefix + "_rates"));
        if (!rates.isEmpty()) detail << i18n("%1 Hz", rates);
        const auto bits = eldList(fields.value(prefix + "_bits"));
        if (!bits.isEmpty()) detail << i18n("%1 bit", bits);
        rows.append(QVariantMap{{"title", format}, {"value", detail.join(QStringLiteral(" · "))}});
    }
    if (rows.size() == receiverRows)
        rows.append(QVariantMap{{"title", i18n("Audio formats")}, {"value", i18n("Unavailable")}});
    return {{"key", key}, {"title", transport == "DisplayPort"
        ? i18n("DisplayPort audio capabilities") : i18n("HDMI audio capabilities")}, {"rows", rows}};
}

QVariantList receiverSections(const QSet<int> &cards) {
    static const QRegularExpression entryName(QRegularExpression::anchoredPattern(
        QStringLiteral("eld#[0-9]{1,6}(?:\\.[0-9]{1,6})?")));
    auto ordered = cards.values();
    std::sort(ordered.begin(), ordered.end());
    QVariantList result;
    for (const auto card : ordered) {
        const QDir directory(QStringLiteral("/proc/asound/card%1").arg(card));
        const auto entries = directory.entryList({"eld#*"}, QDir::Files | QDir::Readable | QDir::NoSymLinks);
        for (const auto &entry : entries) {
            if (!entryName.match(entry).hasMatch()) continue;
            QFile file(directory.filePath(entry));
            if (!file.open(QIODevice::ReadOnly)) continue;
            const auto section = receiverAudio(file.read(8193), QString::number(card) + '-' + entry);
            if (!section.isEmpty()) result.append(section);
        }
    }
    return result;
}

bool isStreamMode(AudioOutputs::Mode mode) {
    return mode == AudioOutputs::Playback || mode == AudioOutputs::Recording;
}

std::optional<QVariantList> audioStreams(const QString &server, bool input) {
    const auto raw = pulseCommand(server, {"--format=json", "list", input ? "source-outputs" : "sink-inputs"});
    if (!raw) return std::nullopt;
    const auto streams = QJsonDocument::fromJson(*raw);
    if (!streams.isArray()) return std::nullopt;

    QVariantList result;
    for (const auto &entry : streams.array()) {
        const auto stream = entry.toObject();
        const auto props = stream.value("properties").toObject();
        const auto index = stream.value("index").toInteger(-1);
        const auto device = stream.value(input ? "source" : "sink").toInteger(-1);
        const auto serialValue = props.value("object.serial");
        const auto serial = serialValue.isString() ? serialValue.toString()
            : QString::number(serialValue.toInteger(-1));
        bool validSerial = false;
        const auto objectSerial = serial.toULongLong(&validSerial);
        if (!validSerial || !objectSerial || serial.startsWith('-') || index < 0 || device < 0
            || index > std::numeric_limits<uint>::max() || device > std::numeric_limits<uint>::max())
            continue;
        const auto application = audioLabel(props.value("application.name").toString());
        const auto media = audioLabel(props.value("media.name").toString());
        auto label = application.isEmpty() ? media : application;
        const auto detail = label == media ? QString{} : media;
        if (label.isEmpty())
            label = input ? i18n("Recording stream %1", index) : i18n("Playback stream %1", index);
        result.push_back(QVariantMap{{"index", static_cast<uint>(index)}, {"serial", serial},
            {"device", static_cast<uint>(device)}, {"label", label}, {"detail", detail}});
    }
    return result;
}

QVariantMap probe(const QString &server, AudioOutputs::Mode mode) {
    const bool input = mode == AudioOutputs::Inputs || mode == AudioOutputs::Recording;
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
    QSet<int> receiverCards;
    for (const auto &entry : devices.array()) {
        const auto sink = entry.toObject();
        if (input && !isCaptureDevice(sink)) continue;
        const auto name = sink.value("name").toString();
        const auto index = sink.value("index").toInteger(-1);
        if (!sinkName.match(name).hasMatch() || name.startsWith('-') || index < 0 || index > std::numeric_limits<uint>::max())
            continue;
        const auto label = audioLabel(sink.value("description").toString());
        const bool connected = available(sink);
        outputs.push_back(QVariantMap{
            {"name", name}, {"index", static_cast<uint>(index)}, {"label", label.isEmpty() || label == "(null)" ? name : label},
            {"available", connected}, {"current", name == current}
        });
        if (mode == AudioOutputs::Outputs && connected && externalAudioPort(sink)) {
            bool validCard = false;
            const auto card = sink.value("properties").toObject().value("alsa.card").toString().toInt(&validCard);
            if (validCard && card >= 0) receiverCards.insert(card);
        }
    }
    std::sort(outputs.begin(), outputs.end(), [](const QVariant &a, const QVariant &b) {
        return a.toMap().value("label").toString().localeAwareCompare(b.toMap().value("label").toString()) < 0;
    });
    QVariantMap result{{"known", true}, {"outputs", outputs}, {"current", current}};
    if (!receiverCards.isEmpty())
        result["receivers"] = receiverSections(receiverCards);
    if (isStreamMode(mode)) {
        const auto streams = audioStreams(server, input);
        if (!streams) {
            const auto message = input ? i18n("The local recording streams could not be read.")
                                       : i18n("The local playback streams could not be read.");
            return {{"message", message}};
        }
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

QVariantMap findStream(const QVariantMap &state, uint index, const QString &serial) {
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
    if (isStreamMode(mode)) {
        const bool recording = mode == AudioOutputs::Recording;
        const auto currentStream = findStream(before, stream, serial);
        if (currentStream.isEmpty()) {
            before["message"] = recording ? i18n("That recording stream has already ended.")
                                          : i18n("That playback stream has already ended.");
            return before;
        }
        if (currentStream.value("device").toUInt() == index) return before;
        const auto command = recording ? "move-source-output" : "move-sink-input";
        const auto moved = pulseCommand(server, {command, QString::number(stream), QString::number(index)});
        auto after = probe(server, mode);
        const auto updatedStream = findStream(after, stream, serial);
        if (!moved || updatedStream.isEmpty() || updatedStream.value("device").toUInt() != index)
            after["message"] = recording ? i18n("The audio service did not confirm the recording move.")
                                         : i18n("The audio service did not confirm the playback move.");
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
            QStringLiteral("^Event '(?:new|remove|change)' on (sink-input|source-output|sink|source|server)(?: |$)"));
        while (events_.canReadLine()) {
            const auto line = events_.readLine();
            const auto match = event.match(QString::fromUtf8(line));
            if (!active_ || !match.hasMatch() || debounce_.isActive()) continue;
            const auto type = match.captured(1);
            if ((type == "sink-input" && mode_ != Playback) || (type == "source-output" && mode_ != Recording))
                continue;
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
    if (mode < Outputs || mode > Recording || mode_ == mode) return;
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
    if (!active_ || restricted_ || simulated_ || inFlight_ || isStreamMode(mode_) || state_.value("current") == sink
        || !selectable(state_, sink, index))
        return;
    request(sink, index);
}

void AudioOutputs::moveStream(uint stream, const QString &serial, const QString &device, uint index) {
    if (!active_ || restricted_ || simulated_ || inFlight_ || !isStreamMode(mode_)
        || findStream(state_, stream, serial).isEmpty() || !selectable(state_, device, index))
        return;
    request(device, index, stream, serial);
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
