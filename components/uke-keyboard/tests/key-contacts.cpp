// SPDX-License-Identifier: MIT
#include "qt_key_contact.h"
#include <QtGui/QGuiApplication>
#include <QtTest/QTest>

using Qpa = QWindowSystemInterface;
using State = QEventPoint::State;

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
    QQuickWindow window;
    window.setGeometry(0, 0, 640, 400);
    Keys keys(window.contentItem());
    keys.setSize({500, 360});
    keys.setAcceptTouchEvents(true);
    keys.setProperty("joinKeyContacts", true);
    uke::watchKeyContacts(&keys);
    window.show();
    QTest::qWait(40);
    QPointingDevice source("Test", 2222, QInputDevice::DeviceType::TouchScreen,
        QPointingDevice::PointerType::Finger, QInputDevice::Capability::Position, 10, 0);
    Qpa::registerInputDevice(&source);
    const auto point = [&](int id, State state, int x) {
        Qpa::TouchPoint p;
        p.id = id;
        p.state = state;
        p.area = QRectF(0, 0, 4, 4);
        p.area.moveCenter(window.mapToGlobal(QPointF(x, 120)) * window.devicePixelRatio());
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
    if (keys.down.size() != 1 || !keys.up.empty())
        return 1;
    QTest::qWait(70);
    if (keys.down != keys.up || (keys.positions.first() - QPointF(80, 120)).manhattanLength() > 1)
        return 2;
    // Adjacent keys even with a short gap, then a real double tap.
    frame(900, {point(30, State::Pressed, 80)});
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
    if (keys.down.size() != 8 || keys.positions.last().x() != 75)
        return 7;
    frame(1512, {point(36, State::Released, 75)});
    frame(1600, {point(37, State::Pressed, 101)});
    frame(1606, {point(37, State::Updated, 65)});
    if (keys.positions.last().x() <= 100)
        return 8;
    frame(1630, {point(37, State::Released, 65)});
    frame(1700, {point(38, State::Pressed, 99)});
    QTest::qWait(30);
    if (keys.down.size() != 10 || keys.positions.last().x() >= 100)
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
    return 0;
}
