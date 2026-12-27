// SPDX-License-Identifier: MIT
#pragma once
#include <QProcess>
#include <QTimer>

namespace uq {
// Bound the data while the child runs. Checking the size for the first time
// in finished() lets Qt buffer the full stream in the GUI process.
class HelperProcess final : public QProcess {
public:
    explicit HelperProcess(QObject *parent = nullptr, qsizetype errorLimit = 0)
        : QProcess(parent), errorLimit_(errorLimit) {
        setStandardInputFile(nullDevice());
        if (!errorLimit_) setStandardErrorFile(nullDevice());
        deadline_.setSingleShot(true);
        deadline_.setTimerType(Qt::PreciseTimer);
        connect(&deadline_, &QTimer::timeout, this, [this] {
            if (state() == NotRunning) return;
            invalidate();
            kill();
        });
        connect(this, &QProcess::readyReadStandardOutput, this, &HelperProcess::collect);
        if (errorLimit_)
            connect(this, &QProcess::readyReadStandardError, this, &HelperProcess::collectError);
        connect(this, &QProcess::errorOccurred, this, [this](ProcessError error) {
            if (error == FailedToStart) deadline_.stop();
            if (error == FailedToStart || error == ReadError) invalidate();
        });
        // Register before consumers. A finished slot may immediately start
        // the next read on this same process.
        connect(this, &QProcess::finished, this, [this](int code, ExitStatus status) {
            deadline_.stop();
            if (limit_) collect();
            if (errorLimit_) collectError();
            if (code || status != NormalExit) invalidate();
        });
    }
    ~HelperProcess() override {
        // QProcess can emit final I/O signals from its base destructor.
        blockSignals(true);
    }

    // Zero output limit discards unused stdout at the source. An operation
    // with no deadline can wait for authorization and complete its write.
    void run(const QString &program, const QStringList &args, qsizetype limit, int timeoutMs = 0) {
        Q_ASSERT(state() == NotRunning && limit >= 0 && timeoutMs >= 0);
        output_.clear();
        diagnostic_.clear();
        invalid_ = false;
        limit_ = limit;
        setStandardOutputFile(limit ? QString() : nullDevice());
        if (timeoutMs) deadline_.start(timeoutMs);
        start(program, args);
    }

    const QByteArray &output() const { return output_; }
    const QByteArray &diagnostic() const { return diagnostic_; }
    bool complete() const { return state() == NotRunning && !invalid_; }

private:
    using QProcess::start;
    void invalidate() {
        invalid_ = true;
        output_.clear();
    }
    void collect() {
        const auto chunk = readAllStandardOutput();
        if (invalid_) return;
        // Never parse a prefix as a complete status. Continue draining an
        // oversized reply without interrupting an authorized operation.
        if (chunk.size() > limit_ - output_.size()) invalidate();
        else output_.append(chunk);
    }
    void collectError() {
        const auto chunk = readAllStandardError();
        diagnostic_.append(chunk.constData(), qMin(errorLimit_ - diagnostic_.size(), chunk.size()));
    }
    QTimer deadline_;
    const qsizetype errorLimit_;
    qsizetype limit_ = 0;
    QByteArray output_, diagnostic_;
    bool invalid_ = true;
};
}
