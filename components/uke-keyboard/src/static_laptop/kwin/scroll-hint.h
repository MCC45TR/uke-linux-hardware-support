// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#include <QPointF>
#include <QElapsedTimer>
#include <QTimer>
#include <poll.h>
#include <sched.h>
#include <sys/pidfd.h>
#include <unistd.h>

// Only the Wayland client's main thread. Leave existing policy, nice,
// affinity, utilization maximum and any user-selected floor alone.
class ScrollHint final
{
public:
    static constexpr unsigned Floor = 410;
    static constexpr unsigned CoastFloor = 288;
    static constexpr int QuietMs = 180;
    static constexpr int FrameGapMs = 60;
    static constexpr int CoastMs = 310;

    ScrollHint()
    {
        expiry.setSingleShot(true);
        expiry.setTimerType(Qt::PreciseTimer);
        QObject::connect(&expiry, &QTimer::timeout, &expiry, [this] {
            const auto remaining = deadline - elapsed.elapsed();
            if (remaining > 0)
                expiry.start(int(remaining));
            else
                release();
        });
    }

    ~ScrollHint() { reset(); }

    void begin(int id, QPointF point, pid_t client, int dragDistance)
    {
        reset();
        if (id >= 0 && client > 1 && client != getpid()) {
            handle = pidfd_open(client, 0);
            if (handle < 0)
                return;
            contact = id;
            origin = point;
            pid = client;
            threshold = dragDistance;
        }
    }

    // Return true once, when the drag needs a surface observer.
    bool move(int id, QPointF point)
    {
        if (contact < 0 || contact != id)
            return false;
        const bool starting = !appliedFloor;
        if (starting) {
            const auto delta = point - origin;
            if (qMax(qAbs(delta.x()), qAbs(delta.y())) < threshold)
                return false;
            if (qAbs(delta.x()) >= qAbs(delta.y()) || !change(0, Floor)) {
                reset();
                return false;
            }
            appliedFloor = Floor;
            expiry.start(QuietMs);
        }
        origin = point;
        elapsed.start();
        deadline = QuietMs;
        return starting;
    }

    template<typename Surface, typename Signal>
    void observe(Surface *surface, Signal damaged)
    {
        if (!surface || !appliedFloor || repaint)
            return;
        repaint = QObject::connect(surface, damaged, &expiry, [this] {
            if (contact >= 0) {
                if (slowFrames >= 2)
                    return;
                // Count repeated gaps over a 60 Hz frame budget. A pause
                // between bursts is not evidence of a slow repaint.
                if (lastFrame.isValid()) {
                    const auto gap = lastFrame.nsecsElapsed();
                    if (gap > 1000000000LL / 60 && gap < FrameGapMs * 1000000LL)
                        ++slowFrames;
                }
                lastFrame.start();
                return;
            }
            const auto now = elapsed.elapsed();
            if (now < deadline)
                deadline = qMin<qint64>(CoastMs, now + FrameGapMs);
        });
    }

    void lift(int id)
    {
        if (contact < 0 || contact != id)
            return;
        contact = -1;
        if (!appliedFloor || !repaint || elapsed.elapsed() >= QuietMs) {
            release();
            return;
        }
        // Taper unless this drag repeatedly stalled. The bounded coast
        // window never raises the minimum above the active drag level.
        if (slowFrames < 2) {
            if (!change(Floor, CoastFloor)) {
                release();
                return;
            }
            appliedFloor = CoastFloor;
        }
        elapsed.start();
        deadline = FrameGapMs;
        expiry.start(FrameGapMs);
    }

    void reset()
    {
        if (handle < 0)
            return;
        contact = -1;
        release();
    }

private:
    void release()
    {
        lastFrame.invalidate();
        slowFrames = 0;
        if (repaint) {
            QObject::disconnect(repaint);
            repaint = {};
        }
        expiry.stop();
        if (appliedFloor) {
            change(appliedFloor, 0);
            appliedFloor = 0;
        }
        // A paused drag can resume. Keep its identity until lift or cancel.
        if (contact >= 0)
            return;
        if (handle >= 0) {
            close(handle);
            handle = -1;
        }
        pid = -1;
    }

    bool change(unsigned expected, unsigned value)
    {
        sched_attr attr{};
        pollfd watch{handle, POLLIN, 0};
        if (sched_getattr(pid, &attr, sizeof(attr), 0) != 0
            || attr.size < SCHED_ATTR_SIZE_VER1 || attr.sched_util_min != expected
            || (value && (attr.sched_policy != SCHED_OTHER || attr.sched_util_max < value))
            || TEMP_FAILURE_RETRY(poll(&watch, 1, 0)) != 0)
            return false;
        attr.sched_flags = (attr.sched_flags & SCHED_FLAG_RESET_ON_FORK)
            | SCHED_FLAG_KEEP_ALL | SCHED_FLAG_UTIL_CLAMP_MIN;
        attr.sched_util_min = value;
        return sched_setattr(pid, &attr, 0) == 0;
    }

    QTimer expiry;
    QElapsedTimer elapsed;
    QElapsedTimer lastFrame;
    int slowFrames = 0;
    qint64 deadline = 0;
    QMetaObject::Connection repaint;
    int threshold = 0;
    unsigned appliedFloor = 0;
    QPointF origin;
    int contact = -1;
    pid_t pid = -1;
    int handle = -1;
};
