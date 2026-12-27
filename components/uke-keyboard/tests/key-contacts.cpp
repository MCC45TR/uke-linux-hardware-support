// SPDX-License-Identifier: MIT
#include "qt_key_contact.h"
#include <QtGui/QGuiApplication>
#include <QtTest/QTest>
#include <QtQuick/QQuickRenderControl>

using Qpa = QWindowSystemInterface;
using State = QEventPoint::State;

static_assert(uke::keyInputScale(2.5, 2.5) == 1);
static_assert(uke::keyInputScale(2.5, 1) == 2.5);
static_assert(uke::keyInputScale(3.75, 2.5) == 1.5);

class Keys final : public QQuickItem {
public:
    using QQuickItem::QQuickItem;
    QList<int> down, up;
    QList<QPointF> positions;
    void touchEvent(QTouchEvent *event) override {
        for (const auto &p : event->points()) {
            if (p.state() == State::Pressed) {
                down.append(p.id());
                positions.append(p.position());
            } else if (p.state() == State::Released) {
                up.append(p.id());
            }
        }
        event->accept();
    }
};

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    if (qEnvironmentVariableIsSet("UKE_TEST_LEASE")) {
        QQuickRenderControl control;
        QQuickWindow panel(&control);
        const auto name = qEnvironmentVariable("UKE_TEST_OUTPUT");
        if (!name.isEmpty()) {
            for (auto *screen : app.screens())
                if (screen->name() == name)
                    panel.setScreen(screen);
            if (!panel.screen() || panel.screen()->name() != name
                || panel.screen()->virtualSiblings().size() != 2)
                return 45;
        }
        panel.setGeometry(0, 0, 1280, 854);
        panel.contentItem()->setSize({1280, 854});
        const qreal scale = qEnvironmentVariable("QT_SCALE_FACTOR").toDouble();
        if (panel.handle() || !qFuzzyCompare(panel.devicePixelRatio(), scale * 2)
            || !qFuzzyCompare(uke::keyInputScale(panel), scale))
            return 31;
        // The visual layer moves to the lease. Qt virtual keys still
        // need the InputTarget to belong to the locally active window.
        QQuickWindow host;
        host.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus);
        QQuickItem deck(host.contentItem());
        QQuickItem editor(host.contentItem());
        editor.setFlag(QQuickItem::ItemAcceptsInputMethod);
        const auto hasEditor = [&] {
            Qpa::handleFocusWindowChanged(&host, Qt::OtherFocusReason);
            editor.forceActiveFocus();
            app.processEvents();
            return app.focusObject() == &editor && editor.hasActiveFocus();
        };
        if (!hasEditor())
            return 41;
        deck.setParentItem(panel.contentItem());
        editor.setParentItem(&deck);
        if (hasEditor())
            return 42;
        editor.setParentItem(host.contentItem());
        if (!hasEditor())
            return 43;
        deck.setParentItem(nullptr);
        if (!hasEditor())
            return 44;
        Keys keys(panel.contentItem());
        keys.setSize({1280, 854});
        keys.setAcceptTouchEvents(true);
        keys.setProperty("joinKeyContacts", true);
        uke::watchKeyContacts(&keys);
        QPointingDevice device("Panel", 2223, QInputDevice::DeviceType::TouchScreen,
            QPointingDevice::PointerType::Finger, QInputDevice::Capability::Position, 10, 0);
        Qpa::registerInputDevice(&device);
        for (auto pos : {QPointF(102, 96), QPointF(640, 427), QPointF(959.25, 213.25), QPointF(1210, 780)}) {
            Qpa::TouchPoint p;
            p.id = 1;
            p.area = QRectF(0, 0, 4, 4);
            p.area.moveCenter(pos * uke::keyInputScale(panel));
            const auto count = keys.down.size();
            for (auto phase : {State::Pressed, State::Released}) {
                p.state = phase;
                p.pressure = phase == State::Pressed ? 1 : 0;
                Qpa::handleTouchEvent<Qpa::SynchronousDelivery>(&panel, &device, {p});
            }
            if (keys.down.size() != count + 1 || (keys.positions.last() - pos).manhattanLength() > 1)
                return 32;
        }
        return 0;
    }
    QQuickWindow window;
    window.setGeometry(0, 0, 640, 400);
    Keys keys(window.contentItem());
    keys.setSize({500, 360});
    keys.setAcceptTouchEvents(true);
    keys.setProperty("joinKeyContacts", true);
    uke::watchKeyContacts(&keys);
    window.show();
    QTest::qWait(40);
    // Compositor-provided buffer DPR does not multiply QPA coordinates.
    const qreal inputScale = qEnvironmentVariable("QT_SCALE_FACTOR", "1").toDouble();
    const qreal outputScale = qEnvironmentVariable("UKE_TEST_OUTPUT_SCALE", "1").toDouble();
    if (!qFuzzyCompare(window.devicePixelRatio(), inputScale * outputScale))
        return 30;
    QPointingDevice source("Test", 2222, QInputDevice::DeviceType::TouchScreen,
        QPointingDevice::PointerType::Finger, QInputDevice::Capability::Position, 10, 0);
    Qpa::registerInputDevice(&source);
    const auto point = [&](int id, State state, int x) {
        Qpa::TouchPoint p;
        p.id = id;
        p.state = state;
        p.area = QRectF(0, 0, 4, 4);
        p.area.moveCenter(window.mapToGlobal(QPointF(x, 120)) * inputScale);
        p.pressure = state == State::Released ? 0 : 1;
        return p;
    };
    const auto frame = [&](ulong ts, const QList<Qpa::TouchPoint> &points) {
        Qpa::handleTouchEvent<Qpa::SynchronousDelivery>(&window, ts, &source, points);
    };
    // Multiple tracking IDs over one hold, with 22 ms dropouts.
    for (int i = 0; i < 24; ++i) {
        frame(100 + 30*i, {point(i, State::Pressed, 80 + i%2)});
        frame(103 + 30*i, {point(i, State::Updated, 81 + i%2)});
        frame(108 + 30*i, {point(i, State::Released, 81 + i%2)});
    }
    if (!keys.property("contactInterrupted").toBool())
        return 71;
    if (keys.down.size() != 1 || !keys.up.empty())
        return 1;
    if (!QTest::qWaitFor([&] { return keys.down == keys.up; }, 150)
        || (keys.positions.first() - QPointF(80, 120)).manhattanLength() > 1)
        return 2;
    // Adjacent keys even with a short gap, then a real double tap.
    frame(900, {point(30, State::Pressed, 80)});
    if (keys.property("contactInterrupted").toBool())
        return 72;
    frame(950, {point(30, State::Released, 80)});
    frame(955, {point(31, State::Pressed, 175)});
    frame(980, {point(31, State::Released, 175)});
    frame(1040, {point(32, State::Pressed, 175)});
    frame(1100, {point(32, State::Released, 175)});
    QTest::qWait(70);
    if (keys.down.size() != 4 || keys.down != keys.up)
        return 3;
    // Overlapping fingers, lifted in press order.
    frame(1200, {point(33, State::Pressed, 80)});
    frame(1230, {point(33, State::Stationary, 80), point(34, State::Pressed, 220)});
    frame(1260, {point(33, State::Released, 80), point(34, State::Stationary, 220)});
    if (!keys.property("contactInterrupted").toBool())
        return 73;
    frame(1270, {point(34, State::Released, 220)});
    QTest::qWait(70);
    if (keys.down.size() != 6 || keys.down != keys.up)
        return 4;

    QQuickItem a(&keys), b(&keys), c(&keys);
    for (auto *item : {&a, &b, &c}) {
        item->setSize({50, 50});
        item->setProperty("printableContact", true);
    }
    a.setPosition({50, 100});
    b.setPosition({100, 100});
    c.setPosition({50, 150});
    keys.setProperty("contactLayout", QVariant::fromValue<QQuickItem *>(&keys));

    // A single boundary sample can correct a marginal press, but must not
    // move a contact that began in the middle of a key or crossed at speed.
    frame(1400, {point(35, State::Pressed, 99)});
    if (keys.down.size() != 6)
        return 5;
    frame(1408, {point(35, State::Updated, 104)});
    if (keys.down.size() != 7 || keys.positions.last().x() <= 100)
        return 6;
    frame(1420, {point(35, State::Released, 104)});
    frame(1500, {point(36, State::Pressed, 75)});
    if (keys.down.size() != 8 || !qFuzzyCompare(keys.positions.last().x(), qreal(75)))
        return 7;
    frame(1512, {point(36, State::Released, 75)});
    frame(1600, {point(37, State::Pressed, 101)});
    frame(1606, {point(37, State::Updated, 65)});
    if (keys.positions.last().x() <= 100)
        return 8;
    frame(1630, {point(37, State::Released, 65)});
    frame(1700, {point(38, State::Pressed, 99)});
    if (!QTest::qWaitFor([&] { return keys.down.size() == 10; }, 120)
        || keys.positions.last().x() >= 100)
        return 9;
    frame(1800, {point(38, State::Released, 99)});
    QTest::qWait(70);
    if (keys.down != keys.up)
        return 10;

    frame(1900, {point(39, State::Pressed, 95)});
    frame(1950, {point(39, State::Released, 95)});
    frame(1960, {point(40, State::Pressed, 105)});
    frame(2010, {point(40, State::Released, 105)});
    QTest::qWait(70);
    if (keys.down.size() != 12 || keys.down != keys.up)
        return 18;

    // Repeated off-centre taps shift the ambiguous seam, never the interior.
    uke::TapBias profile;
    uke::KeyBoundary adapted;
    for (int i = 0; i < 12; ++i) {
        if (adapted.locate(&keys, {84, 125}, {}, &profile, 100 * i))
            return 40;
        profile.observe({85, 124}, 100 * i + 65, true);
    }
    if (!adapted.locate(&keys, {101, 125}, {}, &profile)
        || adapted.correction({101, 125}).x() >= 0 || adapted.locate(&keys, {107, 125}, {}, &profile))
        return 41;
    if (adapted.locate(nullptr, {84, 125}, {}, &profile) || profile.correction(true, 50) != 0)
        return 42;
    for (int i = 0; i < 12; ++i) {
        adapted.locate(&keys, {65, 125}, {}, &profile, 500 * i);
        profile.observe({65, 125}, 500 * i + 450, true);
        adapted.locate(&keys, {65, 125}, {}, &profile, 500 * i);
        profile.observe({45, 125}, 500 * i + 25, false);
        profile.observe({65, 125}, 500 * i + 70, true);
    }
    if (profile.correction(true, 50) != 0)
        return 43;

    uke::KeyBoundary boundary;
    if (!boundary.locate(&keys, {80, 149}, {}) || boundary.correction({80, 153}).y() <= 1)
        return 11;
    if (boundary.locate(&keys, {99, 149}, {}) || boundary.locate(&keys, {96, 120}, {}))
        return 12;
    if (!boundary.locate(&keys, {96, 120}, {22, 10}))
        return 13;
    b.setX(104);
    if (!boundary.locate(&keys, {101, 120}, {}) || boundary.correction({106, 120}).x() <= 3)
        return 14;
    if (!boundary.locate(&keys, {103, 120}, {}) || boundary.correction({98, 120}).x() >= -3)
        return 15;
    b.setX(116);
    if (boundary.locate(&keys, {108, 120}, {}))
        return 16;
    b.setX(100);
    b.setProperty("printableContact", false);
    if (boundary.locate(&keys, {99, 120}, {}))
        return 17;
    // A rendering stall can make the release timeout and several already
    // timestamped contacts ready on the same turn. The queued reports win.
    const int count = keys.down.size();
    frame(2100, {point(41, State::Pressed, 75)});
    frame(2105, {point(41, State::Released, 75)});
    QTimer::singleShot(42, &window, [&] {
        frame(2110, {point(42, State::Pressed, 75)});
        frame(2117, {point(42, State::Released, 75)});
    });
    QThread::msleep(58);
    if (!QTest::qWaitFor([&] { return keys.down == keys.up; }, 150)
        || keys.down.size() != count + 1)
        return 19;
    // A genuine second tap still wins when it was made after the gap.
    frame(2300, {point(43, State::Pressed, 75)});
    frame(2305, {point(43, State::Released, 75)});
    QTimer::singleShot(42, &window, [&] {
        frame(2350, {point(44, State::Pressed, 75)});
        frame(2360, {point(44, State::Released, 75)});
    });
    QThread::msleep(58);
    QTest::qWait(85);
    if (keys.down.size() != count + 3 || keys.down != keys.up)
        return 20;
    b.setProperty("printableContact", true);
    frame(2400, {point(45, State::Pressed, 99)});
    QTimer::singleShot(18, &window, [&] {
        frame(2405, {point(45, State::Updated, 104)});
        frame(2415, {point(45, State::Released, 104)});
    });
    QThread::msleep(32);
    QTest::qWait(85);
    if (keys.down.size() != count + 4 || keys.down != keys.up || keys.positions.last().x() <= 100)
        return 21;
    // Keep one thumb down while the other intermittently loses contact.
    // Movement of the first thumb must not commit the second thumb early.
    const int before = keys.down.size();
    frame(2600, {point(50, State::Pressed, 220)});
    for (int i = 0; i < 25; ++i) {
        frame(2650 + i*12, {point(50, State::Stationary, 220),
                             point(51+i, State::Pressed, 75)});
        frame(2654 + i*12, {point(50, State::Stationary, 220),
                             point(51+i, State::Released, 75)});
        frame(2658 + i*12, {point(50, State::Updated, 220 + i%2)});
    }
    if (keys.down.size() != before + 2 || keys.up.size() != before)
        return 22;
    if (!QTest::qWaitFor([&] { return keys.up.size() == before + 1; }, 120)
        || keys.up.last() != keys.down.last())
        return 23;
    // A third, distinct press still reaches the correct key. Lifting the
    // first thumb while a release is pending must not lose either release.
    frame(3050, {point(50, State::Stationary, 220), point(80, State::Pressed, 75)});
    frame(3070, {point(50, State::Stationary, 220), point(80, State::Released, 75)});
    frame(3075, {point(50, State::Stationary, 220), point(81, State::Pressed, 130)});
    frame(3080, {point(50, State::Stationary, 220), point(81, State::Released, 130)});
    frame(3085, {point(50, State::Released, 220)});
    QTest::qWait(85);
    if (keys.down.size() != before + 4 || keys.up.size() != keys.down.size()
        || keys.up.last() != keys.down.at(before))
        return 24;
    // Some backends batch the replacement ID with the old ID's release.
    frame(3200, {point(90, State::Pressed, 75)});
    frame(3220, {point(90, State::Released, 75), point(91, State::Pressed, 76)});
    frame(3240, {point(91, State::Released, 75), point(92, State::Pressed, 130)});
    frame(3260, {point(92, State::Released, 130)});
    QTest::qWait(85);
    if (keys.down.size() != before + 6 || keys.up.size() != keys.down.size())
        return 25;
    // A simultaneous chord belongs to the relay if both began on keys.
    frame(3400, {point(93, State::Pressed, 75), point(94, State::Pressed, 130)});
    frame(3410, {point(93, State::Released, 75), point(94, State::Stationary, 130)});
    frame(3420, {point(95, State::Pressed, 75), point(94, State::Stationary, 130)});
    frame(3470, {point(95, State::Released, 75), point(94, State::Released, 130)});
    QTest::qWait(85);
    if (keys.down.size() != before + 8 || keys.up.size() != keys.down.size())
        return 26;
    // Only an already interrupted, short-lived tracking ID gets extra
    // time to recover. A stable hold followed by a real tap stays distinct.
    const int baseline = keys.down.size();
    frame(3600, {point(100, State::Pressed, 75)});
    frame(3605, {point(100, State::Released, 75)});
    frame(3610, {point(101, State::Pressed, 75)});
    frame(3615, {point(101, State::Released, 75)});
    QTest::qWait(44);
    frame(3669, {point(102, State::Pressed, 75)});
    frame(3810, {point(102, State::Released, 75)});
    frame(3855, {point(103, State::Pressed, 75)});
    frame(3860, {point(103, State::Released, 75)});
    if (!QTest::qWaitFor([&] { return keys.up.size() == baseline + 2; }, 150)
        || keys.down.size() != baseline + 2)
        return 27;
    // A deferred release from the previous field must not reach a newly
    // protected editor. Both subsequent taps are delivered natively.
    const auto previousReleases = keys.up.size();
    frame(4100, {point(104, State::Pressed, 75)});
    frame(4110, {point(104, State::Released, 75)});
    keys.setProperty("joinKeyContacts", false);
    QTest::qWait(85);
    if (keys.up.size() != previousReleases)
        return 28;
    frame(4300, {point(105, State::Pressed, 75)});
    frame(4305, {point(105, State::Released, 75)});
    frame(4310, {point(106, State::Pressed, 75)});
    frame(4315, {point(106, State::Released, 75)});
    if (keys.up.size() != previousReleases + 2)
        return 29;
    return 0;
}
