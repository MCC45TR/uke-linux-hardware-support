// SPDX-License-Identifier: MIT
#include "private-bus.hpp"
#include <QDBusMessage>
#include <QDBusVariant>
#include <QDBusVirtualObject>
#include <QTest>

class Display final : public QDBusVirtualObject {
public:
    int level = 15, maximum = 100;
    bool internal = true;
    QList<int> writes;
    QString introspect(const QString &) const override { return {}; }
    bool handleMessage(const QDBusMessage &call, const QDBusConnection &connection) override {
        if (call.member() == "Get") {
            const auto list = QVariant::fromValue(QDBusVariant(QStringList{"panel"}));
            return connection.send(call.createReply(list));
        }
        if (call.member() == "GetAll") {
            const QVariantMap state{{"IsInternal", internal}, {"MaxBrightness", maximum}, {"Brightness", level}};
            return connection.send(call.createReply(state));
        }
        if (call.member() == "SetBrightness" && call.arguments().size() == 2) {
            level = call.arguments().first().toInt();
            writes << level;
            return connection.send(call.createReply());
        }
        return false;
    }
};

class FaceBrightnessTest final : public QObject {
    Q_OBJECT
private slots:
    void release_data() {
        QTest::addColumn<QString>("event");
        for (auto name : {"disconnect", "user", "cap", "service", "external", "already-bright", "cancel"})
            QTest::newRow(name) << QString(name);
    }
    void release() {
        QFETCH(QString, event);
        PrivateBus daemon;
        QVERIFY(daemon.start());
        Display panel;
        auto bus = daemon.connect("brightness");
        const auto service = QStringLiteral("org.kde.ScreenBrightness");
        QVERIFY(bus.registerService(service));
        QVERIFY(bus.registerVirtualObject("/org/kde/ScreenBrightness", &panel, QDBusConnection::SubPath));
        if (event == "external") panel.internal = false;
        if (event == "already-bright") panel.level = 65;
        QProcess helper;
        auto env = QProcessEnvironment::systemEnvironment();
        env.insert("DBUS_SESSION_BUS_ADDRESS", daemon.address);
        helper.setProcessEnvironment(env);
        helper.start(FACE_BRIGHTNESS, {});
        if (event == "cancel") helper.closeWriteChannel();
        const bool refused = event == "external" || event == "already-bright" || event == "cancel";
        if (!refused) {
            QTRY_COMPARE_WITH_TIMEOUT(panel.writes.size(), 1, 3000);
            QCOMPARE(panel.level, 35);
            if (event == "user") panel.level = 23;
            if (event == "cap") panel.maximum = 30;
            if (event == "service") QVERIFY(bus.unregisterService(service));
            helper.closeWriteChannel();
        }
        QTRY_COMPARE_WITH_TIMEOUT(helper.state(), QProcess::NotRunning, 4000);
        QCOMPARE(helper.exitCode(), 0);
        if (refused) QVERIFY(panel.writes.isEmpty());
        else if (event == "disconnect") QCOMPARE(panel.writes, QList<int>({35, 15}));
        else QCOMPARE(panel.writes, QList<int>({35}));
    }
};

QTEST_GUILESS_MAIN(FaceBrightnessTest)
#include "face-brightness.moc"
