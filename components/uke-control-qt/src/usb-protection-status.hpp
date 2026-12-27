// SPDX-License-Identifier: MIT
#pragma once
#include <QByteArray>
#include <QString>
#include <optional>

namespace uq {
struct UsbProtectionStatus {
    QString bits;
    bool running;
};

// Match the complete reply from usb-protection status in both UIs.
inline std::optional<UsbProtectionStatus> usbProtectionStatus(const QByteArray &reply) {
    const auto line = reply.endsWith('\n') ? reply.chopped(1) : reply;
    if (line.size() != 6 || line[2] != ' ' || line[4] != ' ' || line[3] < '0' || line[3] > '2')
        return std::nullopt;
    for (const auto i : {0, 1, 5})
        if (line[i] != '0' && line[i] != '1') return std::nullopt;
    return UsbProtectionStatus{QString::fromLatin1(line.constData(), 2), line[5] == '1'};
}
}
