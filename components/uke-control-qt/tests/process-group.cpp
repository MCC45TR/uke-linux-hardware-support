// SPDX-License-Identifier: MIT
#include "../src/process-group.hpp"
#include <QScopeGuard>
#include <QTest>
#include <sys/prctl.h>
#include <sys/wait.h>

class ProcessGroupTest final : public QObject {
    Q_OBJECT
private slots:
    void cancelAfterLeaderExit() {
        // The child keeps the output pipe open and ignores TERM. Take
        // responsibility for reaping it after its launcher exits.
        QCOMPARE(::prctl(PR_SET_CHILD_SUBREAPER, 1), 0);
        QProcess job;
        uq::ProcessGroup group;
        job.setUnixProcessParameters(QProcess::UnixProcessFlag::CreateNewSession);
        job.start("/usr/bin/sh", {"-c", R"(
            trap 'exit 0' TERM
            /usr/bin/sh -c 'trap "" TERM; echo $$; exec /usr/bin/sleep 10' &
            wait
        )"});
        QVERIFY(job.waitForStarted(3000));
        group.attach(job);
        const auto cleanup = qScopeGuard([&] { group.send(job, SIGKILL); });
        QVERIFY(job.waitForReadyRead(3000));
        const auto child = job.readLine().trimmed().toInt();
        QVERIFY(child > 1);
        group.send(job, SIGTERM);
        QVERIFY(job.waitForFinished(3000));
        QCOMPARE(job.exitCode(), 0);
        int status = 0;
        QCOMPARE(::waitpid(child, &status, WNOHANG), 0);
        group.send(job, SIGKILL);
        pid_t reaped = 0;
        QTRY_VERIFY_WITH_TIMEOUT(reaped == child || (reaped = ::waitpid(child, &status, WNOHANG)) == child, 3000);
        QVERIFY(WIFSIGNALED(status));
        QCOMPARE(WTERMSIG(status), SIGKILL);
        group.release();
        job.start("/usr/bin/sh", {"-c", "exec 1>&-; sleep 0.12; exit 42"});
        QVERIFY(job.waitForStarted(3000));
        group.send(job, SIGKILL);
        QVERIFY(job.waitForFinished(3000));
        QCOMPARE(job.exitCode(), 42);
        QCOMPARE(::prctl(PR_SET_CHILD_SUBREAPER, 0), 0);
    }
};
QTEST_GUILESS_MAIN(ProcessGroupTest)
#include "process-group.moc"
