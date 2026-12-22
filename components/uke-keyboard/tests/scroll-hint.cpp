// SPDX-License-Identifier: GPL-2.0-or-later
#include "static_laptop/kwin/scroll-hint.h"
#include <QCoreApplication>
#include <QEventLoop>
#include <cstdlib>
#include <cstdio>
#include <sys/wait.h>

static void check(bool ok)
{
    if (!ok)
        std::abort();
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    const pid_t child = fork();
    if (!child) {
        alarm(5);
        pause();
        _exit(0);
    }
    check(child > 1);
    auto read = [&] {
        sched_attr state{};
        check(sched_getattr(child, &state, sizeof(state), 0) == 0);
        return state;
    };
    auto change = [&](unsigned floor) {
        auto state = read();
        state.sched_flags = SCHED_FLAG_KEEP_ALL | SCHED_FLAG_UTIL_CLAMP_MIN;
        state.sched_util_min = floor;
        return sched_setattr(child, &state, 0) == 0;
    };
    // Builders may deny scheduler hints. In that case the filter must
    // leave the task untouched, including on destruction.
    const auto before = read();
    const bool supported = before.sched_util_min == 0 && change(ScrollHint::Floor);
    if (supported)
        check(change(0));
    auto checkFloor = [&](unsigned floor) {
        const auto state = read();
        check(state.sched_util_min == (supported ? floor : before.sched_util_min));
        check(state.sched_nice == before.sched_nice && state.sched_policy == before.sched_policy);
        check(state.sched_util_max == before.sched_util_max);
    };
    {
        ScrollHint hint;
        QTimer frames;
        auto drag = [&] {
            hint.begin(7, {}, child, 10);
            if (hint.move(7, {2, -20}))
                hint.observe(&frames, &QTimer::timeout);
        };
        hint.begin(7, {}, child, 10);
        hint.move(7, {0, 9});
        hint.move(8, {0, 20});
        checkFloor(0);
        hint.move(7, {15, 1});
        hint.move(7, {15, 30});
        checkFloor(0);
        drag();
        checkFloor(ScrollHint::Floor);
        hint.reset();
        checkFloor(0);
        QEventLoop loop;
        auto wait = [&](int ms) {
            QTimer::singleShot(ms, Qt::PreciseTimer, &loop, &QEventLoop::quit);
            loop.exec();
        };
        auto lift = [&] { hint.lift(7); };
        auto frame = [&] { check(QMetaObject::invokeMethod(&frames, "timeout")); };
        drag();
        frame();
        wait(23);
        frame();
        lift();
        checkFloor(ScrollHint::CoastFloor);
        drag();
        frame();
        for (int i = 0; i < 2; ++i) {
            wait(23);
            check(!hint.move(7, {2, -30.0 - i}));
            frame();
        }
        lift();
        checkFloor(ScrollHint::Floor);
        wait(ScrollHint::FrameGapMs + 50);
        checkFloor(0);
        drag();
        lift();
        checkFloor(ScrollHint::CoastFloor);
        wait(ScrollHint::FrameGapMs + 50);
        checkFloor(0);
        frames.start(10);
        wait(30);
        checkFloor(0);
        drag();
        lift();
        wait(ScrollHint::QuietMs + 30);
        checkFloor(ScrollHint::CoastFloor);
        wait(ScrollHint::CoastMs - ScrollHint::QuietMs + 30);
        checkFloor(0);
        drag();
        lift();
        hint.reset();
        wait(30);
        checkFloor(0);
        drag();
        lift();
        wait(40);
        frames.stop();
        wait(ScrollHint::FrameGapMs + 50);
        checkFloor(0);
        drag();
        wait(ScrollHint::QuietMs + 100);
        checkFloor(0);
        hint.move(7, {3, -40});
        checkFloor(ScrollHint::Floor);
        hint.reset();
        checkFloor(0);
        if (supported) {
            drag();
            check(change(211));
            lift();
            checkFloor(211);
            check(change(0));
            drag();
            lift();
            check(change(213));
            hint.reset();
            checkFloor(213);
            check(change(0));
            drag();
            lift();
            drag();
            checkFloor(ScrollHint::Floor);
            hint.reset();
            checkFloor(0);
            check(change(123));
            drag();
            checkFloor(123);
            check(change(0));
            drag();
            check(change(222));
            hint.reset();
            checkFloor(222);
            check(change(0));
        }
        drag();
    }
    checkFloor(0);
    kill(child, SIGTERM);
    check(waitpid(child, nullptr, 0) == child);
    std::printf("Scroll scheduling test passed (scheduler support %d)\n", supported);
}
