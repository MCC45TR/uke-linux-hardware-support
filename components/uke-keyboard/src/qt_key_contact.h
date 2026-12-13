// SPDX-License-Identifier: MIT
#pragma once
#include "qt_key_boundary.h"
#include <QtCore/QHash>
#include <QtCore/QPointer>
#include <QtCore/QTimer>
#include <QtGui/QScreen>
#include <QtGui/QTouchEvent>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>
#include <qpa/qwindowsysteminterface.h>

namespace uke {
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
    QTimer sample;
    KeyBoundary edge;
    Point initial;
    ulong started = 0;
    QTimer grace;
    Point pending;
    QPointF last;
    ulong lifted = 0;
    Qt::KeyboardModifiers mods{};
    static constexpr int gapMs = 36;

    QQuickItem *layout() const {
        return keys->property("contactLayout").value<QQuickItem *>();
    }

    bool distinctKeys(QPointF next) const {
        auto *root = layout();
        auto *a = KeyBoundary::keyAt(root, last);
        auto *b = KeyBoundary::keyAt(root, next);
        // Jitter right on the seam must not break a hold. Two definite
        // interior hits on opposite sides must not merge into one tap.
        return a && b && a != b
            && KeyBoundary::box(a).adjusted(3, 3, -3, -3).contains(last)
            && KeyBoundary::box(b).adjusted(3, 3, -3, -3).contains(next);
    }

    void deliverStart(QPointF position) {
        sample.stop();
        if (!window || !edge.low || !edge.high || !source || !layout()
            || !edge.low->isVisible() || !edge.high->isVisible()
            || !edge.low->isEnabled() || !edge.high->isEnabled()) {
            cancel();
            return;
        }
        auto down = initial;
        down.area.translate(edge.correction(position) * window->devicePixelRatio());
        edge = {};
        Qpa::handleTouchEvent<Sync>(window, started, &relay, {down}, mods);
    }

    void finish() {
        grace.stop();
        source.clear();
        if (window)
            Qpa::handleTouchEvent<Sync>(window, lifted, &relay, {pending}, mods);
    }

    void cancel() {
        if (!source && !grace.isActive() && ids.isEmpty())
            return;
        const bool deferred = sample.isActive() || edge.low || edge.high;
        sample.stop();
        edge = {};
        grace.stop();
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
        if (type == QEvent::TouchCancel || !touch->pointCount()) {
            if (source != device)
                return false;
            cancel();
            event->accept();
            return true;
        }
        const auto &first = touch->point(0);
        if (type == QEvent::TouchBegin) {
            const bool inside = keys->isVisible() && keys->isEnabled()
                && keys->property("joinKeyContacts").toBool()
                && keys->contains(keys->mapFromScene(first.position()));
            if (grace.isActive()) {
                const auto delta = first.position() - last;
                if (inside && source == device && touch->pointCount() == 1
                    && touch->timestamp() - lifted <= gapMs
                    && QPointF::dotProduct(delta, delta) <= 12 * 12
                    && !distinctKeys(first.position())) {
                    grace.stop();
                    ids.insert(first.id(), pending.id);
                    event->accept();
                    return true;
                }
                finish();
            }
            if (!inside || source || touch->pointCount() != 1)
                return false;
            source = device;
        }
        if (device != source)
            return false;

        if (sample.isActive()) {
            const bool moved = touch->pointCount() == 1 && first.state() == State::Updated
                && touch->timestamp() - started <= KeyBoundary::sampleMs;
            deliverStart(moved ? first.position() : edge.start);
            if (!source || !window) {
                event->accept();
                return true;
            }
        }
        const auto scale = window->devicePixelRatio();
        const QPointF origin = window->screen() ? window->screen()->geometry().topLeft() : QPoint();
        QList<Point> points;
        for (const auto &p : touch->points()) {
            if (p.state() == State::Pressed && !ids.contains(p.id()))
                ids.insert(p.id(), serial = (serial + 1) & 0xffffff);
            if (!ids.contains(p.id()))
                continue;
            Point out;
            out.id = ids.value(p.id());
            out.state = p.state();
            out.pressure = p.pressure();
            out.normalPosition = p.normalizedPosition();
            const auto ellipse = p.ellipseDiameters();
            out.area = QRectF(QPointF(), ellipse.isEmpty() ? QSizeF(4, 4) : ellipse * scale);
            out.area.moveCenter(origin + (p.globalPosition() - origin) * scale);
            points.append(out);
            if (p.state() == State::Released)
                ids.remove(p.id());
        }
        event->accept();
        if (type == QEvent::TouchBegin && points.size() == 1
            && edge.locate(layout(), first.position(), first.ellipseDiameters())) {
            initial = points.first();
            started = touch->timestamp();
            mods = touch->modifiers();
            sample.start();
            return true;
        }
        if (type == QEvent::TouchEnd && points.size() == 1 && ids.isEmpty()
            && points.first().state == State::Released) {
            pending = points.first();
            last = first.position();
            lifted = touch->timestamp();
            mods = touch->modifiers();
            grace.start();
        } else if (!points.isEmpty()) {
            if (ids.isEmpty())
                source.clear();
            Qpa::handleTouchEvent<Sync>(window, touch->timestamp(), &relay, points, touch->modifiers());
        }
        return true;
    }
public:
    explicit KeyContacts(QQuickItem *item) : QObject(item), keys(item) {
        Qpa::registerInputDevice(&relay);
        sample.setSingleShot(true);
        sample.setTimerType(Qt::PreciseTimer);
        sample.setInterval(KeyBoundary::sampleMs);
        connect(&sample, &QTimer::timeout, this, [this] { deliverStart(edge.start); });
        grace.setSingleShot(true);
        grace.setTimerType(Qt::PreciseTimer);
        grace.setInterval(gapMs);
        connect(&grace, &QTimer::timeout, this, &KeyContacts::finish);
        connect(keys, &QQuickItem::windowChanged, this, &KeyContacts::attach);
        connect(keys, &QQuickItem::visibleChanged, this, [this] {
            if (!keys->isVisible())
                cancel();
        });
        attach(keys->window());
    }
};
inline void watchKeyContacts(QQuickItem *item) {
    if (item)
        new KeyContacts(item);
}
}
