// SPDX-License-Identifier: MIT
#include "qt_key_contact.h"
#include <QtCore/QTemporaryDir>
#include <atomic>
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

static int testGrip() {
    // A standard proximity sensor and an SSC algorithm have different
    // semantics. Even a valid raw field on either must be ignored.
    QTemporaryDir fixture;
    QDir tree(fixture.path());
    if (!fixture.isValid() || !tree.mkdir("iio:device3"))
        return 100;
    const auto write = [&tree](const QString &file, const QByteArray &data) {
        QFile attr(tree.filePath("iio:device3/" + file));
        return attr.open(QIODevice::WriteOnly | QIODevice::Truncate)
            && attr.write(data) == data.size();
    };
    if (!write("name", "uke-ssc-sar-algo\n") || !write("ssc_physical", "1\n")
        || !write("ssc_proximity_input_abi", "0\n")
        || !write("ssc_firmware_name", "semtech_sx937x_0\n")
        || !write("in_proximity_raw", "-31\n") || uke::readPhysicalSar(tree))
        return 101;
    if (!write("name", "uke-ssc-sar-sensor\n") || uke::readPhysicalSar(tree) != -31)
        return 102;
    for (auto invalid : {"", "42 34", "0.5", "nan", "2147483648", "98x"}) {
        if (!write("in_proximity_raw", invalid) || uke::readPhysicalSar(tree))
            return 103;
    }
    if (!write("in_proximity_raw", "42") || !write("ssc_physical", "0") || uke::readPhysicalSar(tree)
        || !write("ssc_physical", "1") || !write("ssc_firmware_name", "other") || uke::readPhysicalSar(tree))
        return 104;

    uke::SarLevels signal;
    qint64 now = 0;
    for (int i = 0; i < 24; ++i) {
        signal.observe(i == 10 ? 900 : i % 7, now += 2000);
        if (signal.level(now))
            return 105;
    }
    signal = {};
    for (int value : {10, 14, 12, 15, 190, 180, 200, 185})
        signal.observe(value, now += 2000);
    if (signal.level(now))
        return 106;
    signal.observe(188, now += 2000);
    if (signal.level(now) != 2 || signal.level(now + 7000))
        return 107;
    signal.observe(11, now += 2000);
    if (signal.level(now))
        return 108;
    signal.observe(12, now += 2000);
    if (signal.level(now) != 1)
        return 109;
    signal.observe(105, now += 2000);
    if (signal.level(now))
        return 110;
    signal.pause();
    signal.observe(188, now += 2000);
    if (signal.level(now))
        return 111;
    return 0;
}

static int testAsyncGrip() {
    static qint64 now = 0;
    static std::atomic<int> code{0}, reads{0};
    static std::atomic<bool> onGui{false};
    uke::GripSampler sensor([]() -> std::optional<int> {
        onGui = QThread::isMainThread();
        ++reads;
        return code == -1 ? std::nullopt : std::optional<int>(code.load());
    }, [] { return now; });
    const auto done = [&] { return QTest::qWaitFor([&] { return !sensor.pending(); }, 1500); };
    sensor.request();
    sensor.request();
    if (!done() || reads != 1 || onGui)
        return 122;
    sensor.request();
    if (sensor.pending())
        return 123;
    for (int value : {1, 2, 3, 80, 83, 81, 82, 80}) {
        code = value;
        now += 2000;
        sensor.request();
        if (!done())
            return 124;
    }
    if (sensor.level() != 2 || reads != 9)
        return 125;
    now += 2000;
    sensor.request();
    if (sensor.pending())
        return 126;
    now += 2000;
    sensor.request();
    sensor.reset();
    if (!done() || sensor.level())
        return 127;
    code = -1;
    now += 5000;
    sensor.request();
    if (!done() || sensor.level())
        return 128;
    now += 20000;
    sensor.request();
    if (sensor.pending())
        return 129;
    return 0;
}

static int testBoundaries() {
    QQuickItem root;
    root.setSize({500, 300});
    uke::TapBias model;
    const QRectF left{50, 50, 50, 50}, right{350, 50, 50, 50};
    ulong t = 10;
    const auto train = [&](QRectF key, QPointF offset, int level = 0, int count = 16) {
        for (int i = 0; i < count; ++i) {
            const auto p = key.center() + offset;
            model.begin(&root, key, p, t, level);
            model.observe(p, t + 60, true);
            t += 100;
        }
    };
    const auto shift = [&](QRectF key, int level = 0, bool horizontal = true) {
        model.begin(&root, {}, {}, t, level);
        return model.correction(horizontal, 50, key, key.translated(horizontal ? 50 : 0, horizontal ? 0 : 50));
    };
    model.begin(&root, {}, {}, t);
    const auto posterior = [&](int a, int b, qreal offset = 0.) {
        return model.posteriorShift(left, left.translated(50, 0), 50, 12, offset, a, b);
    };
    if (posterior(1, 1) != 0 || posterior(4, 0) <= 0 || posterior(0, 4) >= 0
        || posterior(8, 0) > 1.5 || posterior(8, 0, 4) != 4)
        return 130;
    train(left, {10, 0}, 0, 7);
    if (shift(left) != 0)
        return 112;
    train(left, {10, 0});
    if (posterior(0, 0) <= 0 || posterior(0, 8) >= 0)
        return 131;
    train(right, {-10, 0});
    if (shift(left) != 4 || shift(right) != -4 || shift(left, 0, false) != 0)
        return 113;
    // Local evidence overrides the broader region in a different row.
    const auto bottom = left.translated(0, 150);
    train(bottom, {-10, 8});
    if (shift(left) != 4 || shift(bottom) != -4 || shift(bottom, 0, false) != 4)
        return 114;
    model.setContext("symbols");
    if (shift(left) != 0)
        return 115;
    train(left, {-12, 0});
    model.setContext("");
    if (shift(left) != 4)
        return 116;
    root.setSize({300, 500});
    if (shift(left) != 0)
        return 117;
    root.setSize({500, 300});
    if (shift(left) != 4)
        return 118;
    model = {};
    for (int i = 0; i < 24; ++i) {
        train(left, {10, 0}, 1, 1);
        train(left, {-10, 0}, 2, 1);
    }
    if (shift(left, 1) != 4 || shift(left, 2) != -4 || shift(left) != 0)
        return 119;
    // One anomalous tap cannot reverse a mature estimate. Consistent
    // changes must still overcome it in a bounded number of observations.
    train(left, {-12, 0}, 1, 1);
    if (shift(left, 1) <= 0)
        return 120;
    train(left, {-12, 0}, 1, 72);
    if (shift(left, 1) >= 0)
        return 121;
    return 0;
}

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
    if (const int error = testGrip())
        return error;
    if (const int error = testAsyncGrip())
        return error;
    if (const int error = testBoundaries())
        return error;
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
    a.setProperty("text", QStringLiteral("e"));
    b.setProperty("text", QStringLiteral("r"));
    if (!adapted.locate(&keys, {100.5, 125}, {}, &profile, 0, 0, QStringLiteral("eeee"))
        || adapted.correction({100.5, 125}).x() >= 0
        || !adapted.locate(&keys, {99.5, 125}, {}, &profile, 0, 0, QStringLiteral("rrrr"))
        || adapted.correction({99.5, 125}).x() <= 0
        || adapted.locate(&keys, {110, 125}, {}, &profile, 0, 0, QStringLiteral("eeee")))
        return 132;
    for (int i = 0; i < 12; ++i) {
        if (adapted.locate(&keys, {84, 125}, {}, &profile, 100 * i))
            return 40;
        profile.observe({85, 124}, 100 * i + 65, true);
    }
    if (!adapted.locate(&keys, {101, 125}, {}, &profile)
        || adapted.correction({101, 125}).x() >= 0 || adapted.locate(&keys, {107, 125}, {}, &profile))
        return 41;
    if (adapted.locate(nullptr, {84, 125}, {}, &profile) || profile.correction(true, 50, adapted.box(&a), adapted.box(&b)) != 0)
        return 42;
    for (int i = 0; i < 12; ++i) {
        adapted.locate(&keys, {65, 125}, {}, &profile, 500 * i);
        profile.observe({65, 125}, 500 * i + 450, true);
        adapted.locate(&keys, {65, 125}, {}, &profile, 500 * i);
        profile.observe({45, 125}, 500 * i + 25, false);
        profile.observe({65, 125}, 500 * i + 70, true);
    }
    if (profile.correction(true, 50, adapted.box(&a), adapted.box(&b)) != 0)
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
    // Only a clean floating letter should be up before the event loop
    // runs again. Keep ID recovery on fragments, holds and drift.
    keys.setProperty("floatingKeys", QVariant::fromValue<QQuickItem *>(&keys));
    const int quick = keys.up.size();
    frame(3900, {point(110, State::Pressed, 75)});
    frame(3980, {point(110, State::Released, 75)});
    if (keys.up.size() != quick + 1)
        return 74;
    frame(3990, {point(111, State::Pressed, 75)});
    frame(3997, {point(111, State::Released, 75)});
    frame(4010, {point(112, State::Pressed, 75)});
    frame(4070, {point(112, State::Released, 75)});
    if (keys.up.size() != quick + 1 || keys.down.size() != quick + 2)
        return 75;
    if (!QTest::qWaitFor([&] { return keys.up.size() == quick + 2; }, 150))
        return 76;
    frame(4100, {point(113, State::Pressed, 75)});
    frame(4160, {point(113, State::Updated, 89)});
    frame(4180, {point(113, State::Released, 75)});
    if (keys.up.size() != quick + 2)
        return 77;
    frame(4200, {point(114, State::Pressed, 125)});
    frame(4700, {point(114, State::Released, 125)});
    if (keys.up.size() != quick + 3)
        return 78;
    if (!QTest::qWaitFor([&] { return keys.up.size() == quick + 4; }, 150))
        return 79;
    keys.setProperty("floatingKeys", QVariant());

    // A deferred release from the previous field must not reach a newly
    // protected editor. Both subsequent taps are delivered natively.
    const auto previousReleases = keys.up.size();
    frame(5100, {point(104, State::Pressed, 75)});
    frame(5110, {point(104, State::Released, 75)});
    keys.setProperty("joinKeyContacts", false);
    QTest::qWait(85);
    if (keys.up.size() != previousReleases)
        return 28;
    frame(5300, {point(105, State::Pressed, 75)});
    frame(5305, {point(105, State::Released, 75)});
    frame(5310, {point(106, State::Pressed, 75)});
    frame(5315, {point(106, State::Released, 75)});
    if (keys.up.size() != previousReleases + 2)
        return 29;
    return 0;
}
