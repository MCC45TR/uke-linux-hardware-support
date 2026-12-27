// SPDX-License-Identifier: MIT
#include "../src/helper-process.hpp"
#include "../src/usb-protection-status.hpp"
#include <QTest>

class HelperProcessTest final : public QObject {
    Q_OBJECT
private slots:
    void limitsAndReuse() {
        uq::HelperProcess job(nullptr, 300);
        auto run = [&job](const QString &body, int size) {
            job.run("/usr/bin/sh", {"-ec", body}, size);
            QTRY_COMPARE_WITH_TIMEOUT(job.state(), QProcess::NotRunning, 10000);
        };
        QVERIFY(!job.complete());
        run("head -c 4096 /dev/zero; head -c 1048576 /dev/zero >&2", 4096);
        QVERIFY(job.complete());
        QCOMPARE(job.output(), QByteArray(4096, '\0'));
        QCOMPARE(job.diagnostic(), QByteArray(300, '\0'));

        run("printf '10 2 1\\n'; printf x", 7);
        QVERIFY(!job.complete());
        QVERIFY(job.output().isEmpty());
        QVERIFY(job.diagnostic().isEmpty());

        run("head -c 1048576 /dev/zero; echo completed >&2; exit 75", 4096);
        QCOMPARE(job.exitCode(), 75);
        QVERIFY(!job.complete());
        QVERIFY(job.output().isEmpty());
        QCOMPARE(job.diagnostic(), QByteArray("completed\n"));

        run("head -c 1048576 /dev/zero; printf done >&2", 0);
        QVERIFY(job.complete());
        QVERIFY(job.output().isEmpty());
        QCOMPARE(job.diagnostic(), QByteArray("done"));
        run("printf ok", 2);
        QVERIFY(job.complete());
        QCOMPARE(job.output(), QByteArray("ok"));
        QVERIFY(job.diagnostic().isEmpty());
    }

    void refusesFailedAndLateReports() {
        uq::HelperProcess job;
        job.run("/usr/bin/sh", {"-c", "printf '00 1 1\\n'; exit 1"}, 16);
        QTRY_COMPARE(job.state(), QProcess::NotRunning);
        QVERIFY(!job.complete());
        QVERIFY(job.output().isEmpty());
        job.run("/usr/bin/sh", {"-c", "printf '01 2 1\\n'; exec sleep 15"}, 16, 200);
        QTRY_COMPARE_WITH_TIMEOUT(job.state(), QProcess::NotRunning, 4000);
        QVERIFY(!job.complete());
        QVERIFY(job.output().isEmpty());
        job.run("/does/not/exist/uke-helper", {}, 4096, 100);
        QTRY_COMPARE(job.state(), QProcess::NotRunning);
        QVERIFY(!job.complete());
        job.run("/usr/bin/sh", {"-ec", "sleep 0.25; printf late"}, 4);
        QTRY_COMPARE(job.state(), QProcess::NotRunning);
        QVERIFY(job.complete());
        QCOMPARE(job.output(), QByteArray("late"));
    }

    void canStartReadbackInsideFinished() {
        uq::HelperProcess job;
        int calls = 0;
        connect(&job, &QProcess::finished, this, [&job, &calls] {
            ++calls;
            QVERIFY(job.complete());
            if (calls == 1) {
                QVERIFY(job.output().isEmpty());
                job.run("/usr/bin/sh", {"-c", "printf verified"}, 8, 3000);
            }
        });
        job.run("/usr/bin/sh", {"-c", "printf saved"}, 0);
        QTRY_COMPARE(calls, 2);
        QCOMPARE(job.output(), QByteArray("verified"));
    }

    void usbStatus() {
        for (const auto *bits : {"00", "01", "10", "11"}) {
            for (const auto *mode : {"0", "1", "2"}) {
                for (const auto *running : {"0", "1"}) {
                    auto bytes = QByteArray(bits) + " " + mode + " " + running;
                    for (const auto &line : {bytes, bytes + '\n'}) {
                        const auto status = uq::usbProtectionStatus(line);
                        QVERIFY(status);
                        QCOMPARE(status->bits, QString::fromLatin1(bits));
                        QCOMPARE(status->running, running[0] == '1');
                    }
                }
            }
        }
        for (const auto *bad : {"", "01", "00 2", "20 1 1", "ab 1 1", "00 3 1",
                                "00 2 9", "00 2 1\n\n", " 00 2 1", "00 2 1 x", "00-2-1"})
            QVERIFY(!uq::usbProtectionStatus(bad));
        QVERIFY(!uq::usbProtectionStatus(QByteArray("00 2 1\0", 7)));
    }
};
QTEST_GUILESS_MAIN(HelperProcessTest)
#include "helper-process.moc"
