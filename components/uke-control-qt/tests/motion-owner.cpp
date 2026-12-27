// SPDX-License-Identifier: MIT
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDir>
#include <QFile>
#include <QProcess>
#include <QProcessEnvironment>
#include <QScopeGuard>
#include <QTemporaryDir>
#include <QTest>

class Accelerometer final : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "net.hadess.SensorProxy")
    Q_PROPERTY(QString AccelerometerTilt READ tilt)
public:
    int claims = 0;
    QString tilt() const { return "face-up"; }
public slots:
    void ClaimAccelerometer() { ++claims; }
};

class MotionOwnerTest final : public QObject {
    Q_OBJECT
private slots:
    void reconnect_data() {
        QTest::addColumn<QByteArray>("flags");
        QTest::addColumn<int>("claims");
        QTest::addColumn<bool>("handover");
        QTest::newRow("lift") << QByteArray("1") << 1 << false;
        QTest::newRow("hold") << QByteArray("2") << 1 << false;
        QTest::newRow("all") << QByteArray("7") << 1 << false;
        QTest::newRow("saver-only") << QByteArray("4") << 0 << false;
        QTest::newRow("handover") << QByteArray("3") << 1 << true;
    }

    void reconnect() {
        QFETCH(QByteArray, flags);
        QFETCH(int, claims);
        QFETCH(bool, handover);
        QTemporaryDir home;
        QVERIFY(home.isValid());
        QVERIFY(QDir(home.path()).mkdir("uke-control"));
        QFile settings(home.filePath("uke-control/motion-screen"));
        QVERIFY(settings.open(QIODevice::WriteOnly));
        QCOMPARE(settings.write(flags), 1);
        settings.close();

        // Start an isolated bus without service activation or system connections.
        QFile config(home.filePath("bus.conf"));
        QVERIFY(config.open(QIODevice::WriteOnly));
        QVERIFY(config.write(R"(<busconfig><type>session</type>
          <listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>
          <policy context="default"><allow send_destination="*"/>
          <allow receive_sender="*"/><allow own="*"/></policy></busconfig>)") > 0);
        config.close();
        QProcess daemon, helper;
        const auto cleanup = qScopeGuard([&] {
            for (auto *child : {&helper, &daemon}) {
                if (child->state() == QProcess::NotRunning) continue;
                child->terminate();
                if (!child->waitForFinished(1500)) child->kill();
            }
        });
        daemon.start(DBUS_DAEMON, {"--nofork", "--print-address=1", "--config-file=" + config.fileName()});
        QVERIFY(daemon.waitForReadyRead(3000));
        const auto address = QString::fromUtf8(daemon.readLine()).trimmed();
        QVERIFY(address.startsWith("unix:"));
        auto first = QDBusConnection::connectToBus(address, "first");
        auto second = QDBusConnection::connectToBus(address, "second");
        const auto disconnect = qScopeGuard([] {
            QDBusConnection::disconnectFromBus("first");
            QDBusConnection::disconnectFromBus("second");
        });
        const QString sensor = "net.hadess.SensorProxy";
        const QString client = "org.uke.MotionScreen";
        Accelerometer original, replacement;
        const auto attributes = QDBusConnection::ExportAllSlots | QDBusConnection::ExportAllProperties;
        QVERIFY(first.registerObject("/net/hadess/SensorProxy", &original, attributes));
        QVERIFY(second.registerObject("/net/hadess/SensorProxy", &replacement, attributes));
        QVERIFY(first.registerService(sensor));
        auto env = QProcessEnvironment::systemEnvironment();
        env.insert("XDG_CONFIG_HOME", home.path());
        env.insert("XDG_RUNTIME_DIR", home.path());
        env.insert("DBUS_SESSION_BUS_ADDRESS", address);
        env.insert("DBUS_SYSTEM_BUS_ADDRESS", address);
        helper.setProcessEnvironment(env);
        helper.start(MOTION_HELPER, {"--service"});
        QVERIFY(helper.waitForStarted(3000));
        QTRY_VERIFY_WITH_TIMEOUT(first.interface()->isServiceRegistered(client).value(), 3000);
        const auto owner = first.interface()->serviceOwner(client).value();
        QVERIFY(!owner.isEmpty());
        QCOMPARE(original.claims, claims);
        if (handover) {
            using Bus = QDBusConnectionInterface;
            QCOMPARE(second.interface()->registerService(sensor, Bus::QueueService).value(), Bus::ServiceQueued);
        }
        QVERIFY(first.unregisterService(sensor));
        if (!handover) {
            QTest::qWait(100);
            QVERIFY(second.registerService(sensor));
        }
        if (claims) QTRY_COMPARE_WITH_TIMEOUT(replacement.claims, 1, 3000);
        QTest::qWait(100);
        QCOMPARE(first.interface()->serviceOwner(client).value(), owner);
        QCOMPARE(helper.state(), QProcess::Running);
        QCOMPARE(original.claims, claims);
        QCOMPARE(replacement.claims, claims);
        QVERIFY(settings.open(QIODevice::ReadOnly));
        QCOMPARE(settings.readAll(), flags);
    }
};

QTEST_GUILESS_MAIN(MotionOwnerTest)
#include "motion-owner.moc"
