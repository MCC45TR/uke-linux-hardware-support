// SPDX-License-Identifier: MIT
#include "../src/helper-process.hpp"
#include "../src/quick-state.hpp"
#include "../src/torch-events.hpp"
#include <QDBusMessage>
#include "private-bus.hpp"
#include <QJsonDocument>
#include <QSignalSpy>
#include <QTest>

class QuickStateTest final : public QObject {
    Q_OBJECT
private slots:
    void staleAlarm() {
        uq::LatestRead reads;
        QVariantMap schedule{{"night", true}, {"wake", "alarm"}};
        QVERIFY(uq::usesAlarm(schedule));
        reads.request();
        QVERIFY(reads.start());
        uq::HelperProcess old;
        old.run("/usr/bin/sh", {"-ec", "sleep 0.08; printf old"}, 32, 2500);
        schedule["night"] = false;
        reads.invalidate();
        QVERIFY(!uq::usesAlarm(schedule));
        schedule["night"] = true;
        schedule["wake"] = "learn";
        QVERIFY(!uq::usesAlarm(schedule));
        schedule["wake"] = "06:40";
        QVERIFY(!uq::usesAlarm(schedule));
        schedule["wake"] = "alarm";
        for (int n = 0; n < 500; ++n) {
            reads.request();
            QVERIFY(!reads.start());
        }
        QTRY_COMPARE(old.state(), QProcess::NotRunning);
        QVERIFY(old.complete());
        QVERIFY(!reads.finish());
        QVERIFY(reads.start());
        QVERIFY(reads.finish());
        QVERIFY(!reads.start());
        QVERIFY(!reads.active());
        reads.request();
        QVERIFY(reads.start());
        reads.request();
        reads.invalidate();
        QVERIFY(!reads.finish());
        QVERIFY(!reads.start());
    }
    void alarmReply() {
        const auto now = QDateTime::currentSecsSinceEpoch();
        auto sample = [now](int offset) {
            const auto time = QDateTime::fromSecsSinceEpoch(now + offset);
            return QJsonObject{{"unix", now + offset}, {"time", time.toString("HH:mm")}};
        };
        QVERIFY(!uq::nextAlarm({}, now));
        QVERIFY(!uq::nextAlarm(sample(-1), now));
        QVERIFY(!uq::nextAlarm(sample(0), now));
        QCOMPARE(uq::nextAlarm(sample(1), now).value(), sample(1)["time"].toString());
        QCOMPARE(uq::nextAlarm(sample(43200), now).value(), sample(43200)["time"].toString());
        QVERIFY(uq::nextAlarm(sample(43201), now).value().isEmpty());
        QVERIFY(!uq::nextAlarm(sample(86401), now));
        QVERIFY(uq::nextAlarm({{"unix", QJsonValue::Null}, {"time", QJsonValue::Null}}, now).value().isEmpty());
        QVERIFY(!uq::nextAlarm({{"unix", now + 60}, {"time", "25:60"}}, now));
        auto wrong = sample(120);
        wrong["time"] = sample(60)["time"];
        QVERIFY(!uq::nextAlarm(wrong, now));
        uq::HelperProcess failed;
        failed.run("/usr/bin/sh", {"-c", "printf '%s' \"$1\"; exit 42", "alarm",
                   QString::fromUtf8(QJsonDocument(sample(120)).toJson())}, 4096, 2500);
        QTRY_COMPARE(failed.state(), QProcess::NotRunning);
        QVERIFY(!failed.complete());
        QVERIFY(failed.output().isEmpty());
    }
    void penLevels() {
        QCOMPARE(uq::penLevel({}), -1);
        QCOMPARE(uq::penLevel("n/a"), -1);
        QCOMPARE(uq::penLevel(true), -1);
        for (int n = 0; n <= 255; ++n)
            QCOMPARE(uq::penLevel(QVariant::fromValue(uchar(n))), n <= 100 ? n : -1);
    }
    void independentSources() {
        uq::LatestRead mode, pen, session;
        for (auto *read : {&mode, &pen, &session}) {
            read->request();
            QVERIFY(read->start());
        }
        for (int i = 0; i < 1000; ++i) {
            mode.request();
            session.request();
        }
        pen.invalidate();
        mode.invalidate(); // A fresh property arrived before the old Get.
        QVERIFY(!session.finish());
        QVERIFY(session.start());
        for (auto *read : {&pen, &mode}) {
            QVERIFY(!read->finish());
            QVERIFY(!read->start());
        }
        QVERIFY(session.finish());
        QVERIFY(!session.waiting());
        pen.request();
        QVERIFY(pen.start());
        QVERIFY(pen.finish());
    }
    void torchOwner() {
        PrivateBus daemon;
        QVERIFY(daemon.start());
        auto bus = daemon.connect("torch-test");
        auto first = daemon.connect("torch-one");
        auto second = daemon.connect("torch-two");
        using Events = uq::TorchEvents;
        Events events(nullptr, bus);
        QSignalSpy owner(&events, &Events::ownerChanged);
        QSignalSpy update(&events, &Events::stateChanged);
        auto signal = QDBusMessage::createSignal(Events::path, Events::interface, "StateChanged");
        QVERIFY(first.registerService(Events::service));
        QTRY_COMPARE(owner.size(), 1);
        QCOMPARE(owner[0][0].toBool(), true);
        QVERIFY(first.send(signal));
        QTRY_COMPARE(update.size(), 1);
        QVERIFY(first.unregisterService(Events::service));
        QTRY_COMPARE(owner.size(), 2);
        QCOMPARE(owner[1][0].toBool(), false);
        QVERIFY(second.registerService(Events::service));
        QTRY_COMPARE(owner.size(), 3);
        QCOMPARE(owner[2][0].toBool(), true);
        QVERIFY(first.send(signal)); // Ignore the former service.
        QVERIFY(second.send(signal));
        QTRY_COMPARE(update.size(), 2);
        QTest::qWait(100);
        QCOMPARE(update.size(), 2);
    }
};

QTEST_GUILESS_MAIN(QuickStateTest)
#include "quick-state.moc"
