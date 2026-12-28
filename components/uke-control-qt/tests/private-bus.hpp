// SPDX-License-Identifier: MIT
#pragma once
#include <QDBusConnection>
#include <QFile>
#include <QProcess>
#include <QTemporaryDir>

// No service activation, host system bus, real session or display hardware.
class PrivateBus {
public:
    bool start() {
        if (!root.isValid()) return false;
        QFile config(root.filePath("session.conf"));
        if (!config.open(QIODevice::WriteOnly)) return false;
        if (config.write(R"(<busconfig><type>session</type>
          <listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>
          <policy context="default"><allow send_destination="*"/>
          <allow receive_sender="*"/><allow own="*"/></policy></busconfig>)") <= 0) return false;
        config.close();
        daemon.start(DBUS_DAEMON, {"--nofork", "--print-address=1", "--config-file=" + config.fileName()});
        if (!daemon.waitForReadyRead(3000)) return false;
        address = QString::fromUtf8(daemon.readLine().trimmed());
        return address.startsWith("unix:");
    }
    QDBusConnection connect(const QString &name) {
        names << name;
        return QDBusConnection::connectToBus(address, name);
    }
    ~PrivateBus() {
        for (const auto &name : names) QDBusConnection::disconnectFromBus(name);
        if (daemon.state() == QProcess::NotRunning) return;
        daemon.terminate();
        if (!daemon.waitForFinished(1500)) {
            daemon.kill();
            daemon.waitForFinished(1500);
        }
    }
    QString address;
private:
    QTemporaryDir root;
    QProcess daemon;
    QStringList names;
};
