// SPDX-License-Identifier: MIT
#include "resource-source.hpp"
#include "native.hpp"
#include <memory>

namespace uq {
namespace {
using RustText = std::unique_ptr<char, decltype(&uke_qt_text_drop)>;

QJsonObject objectFromRust(char *buffer) {
    const RustText owned(buffer, uke_qt_text_drop);
    return owned ? QJsonDocument::fromJson(QByteArray(owned.get())).object() : QJsonObject{};
}
}
QJsonObject resourceSetting(const QString &id, const ResourceRoots &roots) {
    const auto name = id.toUtf8(), proc = roots.proc.toUtf8(), sys = roots.sys.toUtf8();
    return objectFromRust(uke_qt_resource_setting(name.constData(), name.size(), proc.constData(), sys.constData()));
}

QString resourceRefusal(const QJsonObject &setting, const QString &value) {
    const auto document = QJsonDocument(setting).toJson(QJsonDocument::Compact), requested = value.toUtf8();
    const RustText result(uke_qt_resource_refusal(document.constData(), requested.constData(), requested.size()), uke_qt_text_drop);
    return result ? QString::fromUtf8(result.get()) : QStringLiteral("provider_unavailable");
}

QJsonObject resourceRates(const QJsonObject &before, const QJsonObject &after, double seconds) {
    const auto first = QJsonDocument(before).toJson(QJsonDocument::Compact);
    const auto last = QJsonDocument(after).toJson(QJsonDocument::Compact);
    return objectFromRust(uke_qt_resource_rates(first.constData(), last.constData(), seconds));
}

QJsonObject resourceSnapshot(const QString &domain, const ResourceRoots &roots) {
    const auto mode = domain.toUtf8(), proc = roots.proc.toUtf8(), sys = roots.sys.toUtf8();
    return objectFromRust(uke_qt_resource_observations(mode.constData(), proc.constData(), sys.constData()));
}
}
