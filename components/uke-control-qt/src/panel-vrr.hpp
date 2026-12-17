// SPDX-License-Identifier: MIT
#pragma once

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStringList>

namespace uq {
// KScreen::Output::VrrPolicy values, in wire order. A missing value
// means the output does not advertise adaptive sync, even when enabled.
inline const QStringList vrrPolicies{"never", "always", "automatic"};

inline bool hasExternalOutput(const QByteArray &data) {
    const auto outputs = QJsonDocument::fromJson(data).object()["outputs"].toArray();
    bool dsi = false, external = false;
    for (const auto &entry : outputs) {
        const auto output = entry.toObject();
        if (!output["connected"].toBool() || !output["enabled"].toBool()) continue;
        const auto name = output["name"].toString();
        if (name == "DSI-1") dsi = true;
        else if (!name.isEmpty() && !name.startsWith("DSI")) external = true;
    }
    return dsi && external;
}

inline QString panelVrr(const QByteArray &data, const QString &connector) {
    const auto number = connector.mid(4);
    if (!connector.startsWith("DSI-") || number.isEmpty() || number.size() > 3) return {};
    for (const auto digit : number)
        if (digit < u'0' || digit > u'9') return {};

    const auto outputs = QJsonDocument::fromJson(data).object()["outputs"].toArray();
    QString policy;
    for (const auto &entry : outputs) {
        const auto output = entry.toObject();
        if (output["name"].toString() != connector) continue;
        if (!policy.isEmpty() || !output["connected"].toBool() || !output["enabled"].toBool()) return {};
        policy = vrrPolicies.value(output["vrrPolicy"].toInt(-1));
        if (policy.isEmpty()) return {};
    }
    return policy;
}
}
