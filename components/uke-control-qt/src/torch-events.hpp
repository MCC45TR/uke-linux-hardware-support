// SPDX-License-Identifier: MIT
#pragma once
#include <QDBusConnection>
#include <QDBusServiceWatcher>
#include <QObject>

namespace uq {
class TorchEvents final : public QObject {
    Q_OBJECT
public:
    static constexpr auto service = "org.senemos.Uke.Torch";
    static constexpr auto path = "/org/senemos/Uke/Torch";
    static constexpr auto interface = "org.senemos.Uke.Torch1";

    explicit TorchEvents(QObject *parent, QDBusConnection bus = QDBusConnection::systemBus())
        : QObject(parent) {
        auto *owners = new QDBusServiceWatcher(service, bus,
            QDBusServiceWatcher::WatchForOwnerChange, this);
        connect(owners, &QDBusServiceWatcher::serviceOwnerChanged, this,
            [this](const QString &, const QString &, const QString &owner) {
                emit ownerChanged(!owner.isEmpty());
            });
        // Older brokers have no signal. Opening the panel still reads
        // Status and an illuminated torch keeps its safety readback.
        bus.connect(service, path, interface, "StateChanged", this, SLOT(onChange()));
    }
signals:
    void ownerChanged(bool present);
    void stateChanged();
private slots:
    void onChange() { emit stateChanged(); }
};
} // namespace uq
