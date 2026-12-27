// SPDX-License-Identifier: MIT
#ifndef UKE_KEYBOARD_QT_KEY_CONTACT_H
#define UKE_KEYBOARD_QT_KEY_CONTACT_H
#include "qt_key_boundary.h"
#include "qt_grip.h"
#include <QtCore/QMetaProperty>
#include "qt_input_scale.h"
#include <QtCore/QElapsedTimer>
#include <QtCore/QHash>
#include <QtCore/QPointer>
#include <QtCore/QTimer>
#include <QtGui/QScreen>
#include <QtGui/QTouchEvent>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>
#include <qpa/qwindowsysteminterface.h>
#include <utility>

namespace uke {

// Keep rapidly changing key and suggestion labels out of the shared
// distance-field glyph atlas. Set the default before loading the QML scene.
inline void configureKeyRendering(bool raster) {
    if (raster)
        QQuickWindow::setSceneGraphBackend(QStringLiteral("software"));
    QQuickWindow::setTextRenderType(QQuickWindow::NativeTextRendering);
}


// A digitizer can briefly lose a stationary finger and assign a new tracking
// ID. Keep one Qt contact through that gap, before either keyboard starts its
// hold/repeat timers. No per-frame polling and no filtering of touchpad starts.
class KeyContacts final : public QObject {
    using Qpa = QWindowSystemInterface;
    using Point = Qpa::TouchPoint;
    using State = QEventPoint::State;
    using Sync = Qpa::SynchronousDelivery;
    QQuickItem *keys;
    QPointer<QQuickWindow> window;
    QPointer<const QPointingDevice> source;
    QPointingDevice relay{QStringLiteral("Uke key contacts"), qint64(quintptr(this)),
        QInputDevice::DeviceType::TouchScreen, QPointingDevice::PointerType::Finger,
        QInputDevice::Capability::Position, 16, 0};
    QHash<int, int> ids;
    int serial = 0;
    QElapsedTimer armed;
    QTimer sample;
    KeyBoundary edge;
    TapBias profile;
    std::optional<GripSampler> sensor;
    QPointer<QQuickItem> learningLayout;

    bool gripAllowed() const {
        return sensor && keys->property("contactSar").toBool() && keys->isVisible()
            && keys->isEnabled() && layout();
    }

    void resetLearning() {
        profile = {};
        profile.setContext(keys->property("contactContext").toString());
        learningLayout.clear();
        if (sensor)
            sensor->reset();
    }

    bool interrupted = false;
    void interruptGesture(bool value) {
        if (value == interrupted)
            return;
        interrupted = value;
        keys->setProperty("contactInterrupted", value);
    }
    // A full, steady tap on one floating letter need not wait for a
    // replacement tracking ID. Fragments and holds still use the join timer.
    QPointer<QQuickItem> tapKey;
    QPointF tapOrigin;
    ulong tapStart = 0;

    QQuickItem *floatingKeys() const {
        return keys->property("floatingKeys").value<QQuickItem *>();
    }

    void trackTap(const QEventPoint &point, ulong timestamp) {
        if (interrupted) {
            tapKey.clear();
        } else if (point.state() == State::Pressed) {
            tapOrigin = point.position();
            tapStart = timestamp;
            tapKey = KeyBoundary::keyAt(floatingKeys(), tapOrigin);
            if (tapKey && !KeyBoundary::box(tapKey).adjusted(5, 5, -5, -5).contains(tapOrigin))
                tapKey.clear();
        } else if (tapKey) {
            const auto delta = point.position() - tapOrigin;
            if (timestamp - tapStart > 240 || QPointF::dotProduct(delta, delta) > 36)
                tapKey.clear();
        }
    }

    Point initial;
    ulong started = 0;
    QTimer grace;
    Point pending;
    QList<Point> peers;
    ulong frameTime = 0;
    QPointF last;
    ulong lifted = 0;
    Qt::KeyboardModifiers mods{};
    static constexpr int normalGapMs = 36;
    int gapMs = normalGapMs;
    int resumedContact = -1;
    ulong resumedAt = 0;

    // A stalled GUI can wake up with both Wayland packets and an overdue
    // timeout ready. Give the dispatcher one turn to drain those packets.
    // Only the original device timestamps decide if the contacts match.
    bool drainIfLate(QTimer &timer, int limit) {
        if (timer.interval() != limit || armed.elapsed() <= limit)
            return false;
        timer.start(1);
        return true;
    }

    QQuickItem *layout() const {
        return keys->property("contactLayout").value<QQuickItem *>();
    }

    bool distinctKeys(QPointF previous, QPointF next) const {
        auto *root = layout();
        auto *a = KeyBoundary::keyAt(root, previous);
        auto *b = KeyBoundary::keyAt(root, next);
        // Jitter right on the seam must not break a hold. Two definite
        // interior hits on opposite sides must not merge into one tap.
        return a && b && a != b
            && KeyBoundary::box(a).adjusted(3, 3, -3, -3).contains(previous)
            && KeyBoundary::box(b).adjusted(3, 3, -3, -3).contains(next);
    }


    void deliverStart(QPointF position) {
        sample.stop();
        if (!keys->property("joinKeyContacts").toBool() || !window || !edge.low || !edge.high || !source
            || !learningLayout || learningLayout != layout()
            || !edge.low->isVisible() || !edge.high->isVisible()
            || !edge.low->isEnabled() || !edge.high->isEnabled()) {
            cancel();
            return;
        }
        auto down = initial;
        down.area.translate(edge.correction(position) * keyInputScale(*window));
        edge = {};
        Qpa::handleTouchEvent<Sync>(window, started, &relay, {down}, mods);
    }

    void finish() {
        if (!keys->property("joinKeyContacts").toBool()) {
            cancel();
            return;
        }
        grace.stop();
        // Commit evidence only after the lost-ID grace period. A resumed
        // hold or overlapping thumb must never become a training example.
        if (!interrupted && learningLayout && learningLayout == layout()
            && profile.observe(last, lifted, true) && gripAllowed())
            sensor->request();
        profile.cancel();
        if (ids.isEmpty())
            source.clear();
        auto frame = std::exchange(peers, {});
        frame.append(pending);
        if (window)
            Qpa::handleTouchEvent<Sync>(window, frameTime, &relay, frame, mods);
    }

    void cancel() {
        tapKey.clear();
        profile.cancel();
        if (sensor)
            sensor->pause();
        if (!source && !grace.isActive() && ids.isEmpty())
            return;
        const bool deferred = sample.isActive() || edge.low || edge.high;
        sample.stop();
        edge = {};
        grace.stop();
        peers.clear();
        resumedContact = -1;
        ids.clear();
        source.clear();
        if (window && !deferred)
            Qpa::handleTouchCancelEvent<Sync>(window, &relay);
    }

    void attach(QQuickWindow *next) {
        if (window) {
            window->removeEventFilter(this);
            cancel();
        }
        window = next;
        if (window)
            window->installEventFilter(this);
    }

    bool eventFilter(QObject *watched, QEvent *event) override {
        if (watched != window || !event->isPointerEvent())
            return false;
        const auto type = event->type();
        if (type != QEvent::TouchBegin && type != QEvent::TouchEnd
            && type != QEvent::TouchUpdate && type != QEvent::TouchCancel)
            return false;
        auto *touch = static_cast<QTouchEvent *>(event);
        auto *device = touch->pointingDevice();
        if (!device || device == &relay || device->type() != QInputDevice::DeviceType::TouchScreen)
            return false;
        if (!keys->property("joinKeyContacts").toBool()) {
            // Never replay a pending tap when a secure editor takes over.
            cancel();
            return false;
        }
        if (type == QEvent::TouchCancel || !touch->pointCount()) {
            if (source != device)
                return false;
            cancel();
            event->accept();
            return true;
        }
        const auto &first = touch->point(0);
        const auto inside = [this](QPointF pos) {
            return keys->isVisible() && keys->isEnabled()
                && keys->contains(keys->mapFromScene(pos));
        };
        // A second finger can disappear and return in TouchUpdate frames
        // while the first one remains on the surface. Reuse only the
        // missing ID, never restart the other finger's hold timer.
        int resumed = -1;
        const QEventPoint *down = nullptr, *up = nullptr;
        int changes = 0;
        for (const auto &p : touch->points()) {
            if (p.state() == State::Pressed) {
                down = &p;
                ++changes;
            } else if (p.state() == State::Released) {
                up = &p;
                ++changes;
            }
        }
        const auto matches = [&](QPointF previous) {
            const auto delta = down->position() - previous;
            return !ids.contains(down->id()) && QPointF::dotProduct(delta, delta) <= 12 * 12
                && inside(down->position()) && !distinctKeys(previous, down->position());
        };
        if (grace.isActive() && source == device) {
            const bool withinGap = touch->timestamp() - lifted <= static_cast<quint64>(gapMs);
            if (changes == 1 && down && withinGap && matches(last)) {
                grace.stop();
                peers.clear();
                resumed = down->id();
                ids.insert(resumed, pending.id);
                changes = 0;
            } else if (changes || !withinGap) {
                finish();
            }
        }
        if (type == QEvent::TouchBegin && resumed < 0) {
            if (source)
                return false;
            for (const auto &p : touch->points())
                if (!inside(p.position()))
                    return false;
            source = device;
        }
        if (device != source)
            return false;

        if (changes == 2 && down && up && ids.contains(up->id())
            && inside(up->position()) && matches(up->position())) {
            resumed = down->id();
            ids.insert(resumed, ids.take(up->id()));
            changes = 0;
        }

        // A lost ID may continue a hold, but never bridge two glide paths.
        if (resumed >= 0 || touch->pointCount() > 1) {
            profile.cancel();
            interruptGesture(true);
        } else if (type == QEvent::TouchBegin)
            interruptGesture(false);
        if (resumed >= 0) {
            resumedContact = ids.value(resumed);
            resumedAt = touch->timestamp();
        }

        trackTap(first, touch->timestamp());
        if (sample.isActive()) {
            const bool moved = touch->pointCount() == 1 && first.state() == State::Updated
                && touch->timestamp() - started <= KeyBoundary::sampleMs;
            deliverStart(moved ? first.position() : edge.start);
            if (!source || !window) {
                event->accept();
                return true;
            }
        }
        const auto scale = keyInputScale(*window);
        QList<Point> points;
        int release = -1;
        bool moved = false;
        for (const auto &p : touch->points()) {
            if (p.state() == State::Pressed && !ids.contains(p.id()))
                ids.insert(p.id(), serial = (serial + 1) & 0xffffff);
            if (!ids.contains(p.id()))
                continue;
            Point out;
            out.id = ids.value(p.id());
            out.state = p.id() == resumed ? State::Stationary : p.state();
            moved |= out.state == State::Updated;
            if (out.state == State::Released)
                release = points.size();
            out.pressure = p.pressure();
            out.normalPosition = p.normalizedPosition();
            const auto ellipse = p.ellipseDiameters();
            out.area = QRectF(QPointF(), ellipse.isEmpty() ? QSizeF(4, 4) : ellipse * scale);
            out.area.moveCenter(keyNativePosition(*window, p.globalPosition(), scale));
            // Correct simultaneous thumbs independently without delaying
            // either press or learning from a chord or a resumed touch.
            if (out.state == State::Pressed && interrupted && layout()) {
                KeyBoundary seam;
                if (seam.locate(layout(), p.position(), ellipse, &profile, touch->timestamp(),
                                gripAllowed() ? sensor->level() : 0,
                                keys->property("contactPredictions").toString()))
                    out.area.translate(seam.correction(p.position()) * scale);
                profile.cancel();
            }
            points.append(out);
            if (p.state() == State::Released)
                ids.remove(p.id());
        }
        event->accept();
        if (!changes && !moved)
            return true;
        if (!interrupted && type != QEvent::TouchBegin)
            profile.observe(first.position(), touch->timestamp(), false);
        if (type == QEvent::TouchBegin && !interrupted && points.size() == 1) {
            learningLayout = layout();
            if (learningLayout && edge.locate(learningLayout, first.position(), first.ellipseDiameters(),
                                               &profile, touch->timestamp(), gripAllowed() ? sensor->level() : 0,
                                               keys->property("contactPredictions").toString())) {
                initial = points.first();
                started = touch->timestamp();
                mods = touch->modifiers();
                armed.start();
                sample.start(KeyBoundary::sampleMs);
                return true;
            }
        }
        if (release >= 0 && changes == 1 && inside(up->position())) {
            pending = points.takeAt(release);
            last = up->position();
            lifted = touch->timestamp();
            // Only extend a run of lost tracking IDs when a replacement
            // itself vanishes within two 60 Hz frames. Ordinary presses,
            // deliberate re-taps and stable holds keep the usual deadline.
            gapMs = pending.id == resumedContact && lifted - resumedAt <= 33
                ? 2 * normalGapMs : normalGapMs;
            resumedContact = -1;
            if (tapKey && lifted - tapStart >= normalGapMs && ids.isEmpty()
                && KeyBoundary::keyAt(floatingKeys(), last) == tapKey) {
                tapKey.clear();
                frameTime = lifted;
                mods = touch->modifiers();
                finish();
                return true;
            }
            tapKey.clear();
            armed.start();
            grace.start(gapMs);
        }
        if (grace.isActive()) {
            // Preserve the full Qt frame on timeout. Other fingers can
            // still move during the gap without extending its deadline.
            frameTime = touch->timestamp();
            mods = touch->modifiers();
            peers = points;
            if (!moved)
                return true;
            for (auto &p : peers)
                p.state = State::Stationary;
            points.append(pending);
            points.last().state = State::Stationary;
        }
        // Qt Quick can deliver one mixed press/release frame twice to
        // the same item. End the old contacts before starting new ones.
        if (release >= 0 && down) {
            auto closing = points;
            closing.removeIf([](const Point &p) { return p.state == State::Pressed; });
            points.removeIf([](const Point &p) { return p.state == State::Released; });
            for (auto &p : points)
                if (p.state == State::Updated)
                    p.state = State::Stationary;
            Qpa::handleTouchEvent<Sync>(window, touch->timestamp(), &relay, closing, touch->modifiers());
            if (!source || !window)
                return true;
        }
        if (!points.isEmpty()) {
            if (ids.isEmpty())
                source.clear();
            Qpa::handleTouchEvent<Sync>(window, touch->timestamp(), &relay, points, touch->modifiers());
        }
        return true;
    }
public:
    explicit KeyContacts(QQuickItem *item, bool fitted) : QObject(item), keys(item) {
        if (fitted)
            sensor.emplace();
        const auto watch = [this](const char *name, auto callback) {
            const auto *meta = keys->metaObject();
            const int index = meta->indexOfProperty(name);
            if (index >= 0 && meta->property(index).hasNotifySignal())
                QMetaObject::connect(keys, meta->property(index).notifySignal(), this, callback);
        };
        profile.setContext(keys->property("contactContext").toString());
        watch("contactContext", [this] {
            profile.setContext(keys->property("contactContext").toString());
            learningLayout.clear();
        });
        watch("contactUseSar", [this] { resetLearning(); });
        watch("contactSafe", [this] {
            resetLearning();
            if (!keys->property("joinKeyContacts").toBool())
                cancel();
        });
        watch("contactSar", [this] {
            if (sensor && !gripAllowed())
                sensor->pause();
        });
        Qpa::registerInputDevice(&relay);
        sample.setSingleShot(true);
        sample.setTimerType(Qt::PreciseTimer);
        connect(&sample, &QTimer::timeout, this, [this] {
            if (!drainIfLate(sample, KeyBoundary::sampleMs))
                deliverStart(edge.start);
        });
        grace.setSingleShot(true);
        grace.setTimerType(Qt::PreciseTimer);
        connect(&grace, &QTimer::timeout, this, [this] {
            if (!drainIfLate(grace, gapMs))
                finish();
        });
        connect(keys, &QQuickItem::windowChanged, this, &KeyContacts::attach);
        connect(keys, &QQuickItem::visibleChanged, this, [this] {
            if (!keys->isVisible())
                cancel();
        });
        attach(keys->window());
    }
};
inline void watchKeyContacts(QQuickItem *item, bool fitted = false) {
    if (item)
        new KeyContacts(item, fitted);
}
}
#endif
