// SPDX-License-Identifier: MIT
#ifndef UKE_KEYBOARD_QT_KEY_BOUNDARY_H
#define UKE_KEYBOARD_QT_KEY_BOUNDARY_H
#include <QtCore/QPointer>
#include <QtQuick/QQuickItem>

namespace uke {
// Resolve only a shared edge of two printable keys. Neither key text nor
// previous user input is retained. Geometry is in Qt scene coordinates.
struct KeyBoundary {
    QPointer<QQuickItem> low, high;
    QPointF start;
    bool horizontal = true;
    qreal left = 0, right = 0, radius = 0;
    static constexpr int sampleMs = 12;

    static QQuickItem *keyAt(QQuickItem *layout, QPointF scene) {
        if (!layout || !layout->isVisible() || !layout->contains(layout->mapFromScene(scene)))
            return nullptr;
        auto *item = layout;
        while (item) {
            const auto local = item->mapFromScene(scene);
            item = item->childAt(local.x(), local.y());
            if (!item || !item->isEnabled())
                return nullptr;
            if (item->property("printableContact").toBool())
                return item;
            if (item->property("keyType").isValid()) {
                if (item->property("functionKey").toBool())
                    return nullptr;
                const auto text = item->property("text").toString();
                return text.size() == 1 && !text.front().isSpace() ? item : nullptr;
            }
        }
        return nullptr;
    }

    static QRectF box(QQuickItem *key) {
        return key->mapRectToScene(QRectF(QPointF(), key->size()));
    }

    bool locate(QQuickItem *layout, QPointF center, QSizeF ellipse) {
        if (!layout)
            return false;
        auto *hit = keyAt(layout, center);
        if (hit && box(hit).adjusted(5, 5, -5, -5).contains(center))
            return false;
        for (bool x : {true, false}) {
            const auto step = x ? QPointF(8, 0) : QPointF(0, 8);
            auto *a = keyAt(layout, center - step);
            auto *b = keyAt(layout, center + step);
            if (!a || !b || a == b || (hit && hit != a && hit != b))
                continue;
            const auto r = box(a), s = box(b);
            const auto unit = qMin(qMin(r.width(), s.width()), qMin(r.height(), s.height()));
            if (unit < 12)
                continue;
            const auto end = x ? r.right() : r.bottom();
            const auto begin = x ? s.left() : s.top();
            const auto p = x ? center.x() : center.y();
            const auto across = x ? center.y() : center.x();
            const auto diameter = x ? ellipse.width() : ellipse.height();
            // Where no major/minor axes are reported, rely on key pitch.
            // Bound the uncertainty even for very broad contacts.
            const qreal band = qBound(1.0, qMax(0.055 * unit, diameter * 0.20),
                                      qMin(5.0, unit * 0.12));
            if (begin < end - 0.01 || begin - end > qMin(6.0, unit * 0.22)
                || p < end - band || p > begin + band
                || across < (x ? qMax(r.top(), s.top()) : qMax(r.left(), s.left())) + band
                || across > (x ? qMin(r.bottom(), s.bottom()) : qMin(r.right(), s.right())) - band)
                continue;
            low = a;
            high = b;
            start = center;
            horizontal = x;
            left = end;
            right = begin;
            radius = band;
            return true;
        }
        return false;
    }

    QPointF correction(QPointF next) const {
        if (!low || !high || !low->isVisible() || !high->isVisible()
            || !low->isEnabled() || !high->isEnabled())
            return {};
        const auto delta = next - start;
        const auto along = horizontal ? delta.x() : delta.y();
        const auto across = horizontal ? delta.y() : delta.x();
        const auto pos = horizontal ? start.x() : start.y();
        // A large step is the beginning of a swipe. A tangential step has
        // little evidence for moving the target across a row boundary.
        if (delta.manhattanLength() > 4 * radius + (right - left))
            return {};
        const qreal midpoint = (left + right) / 2;
        const qreal estimate = pos + (qAbs(along) > qAbs(across) ? along * 0.7 : 0);
        const bool higher = qAbs(estimate - midpoint) < 0.5 ? pos >= midpoint : estimate > midpoint;
        // Move the initial hit just inside the chosen key. Leave subsequent
        // samples untouched for glide, long presses and alternative selection.
        const qreal offset = higher ? qMax(0.0, right + 1.0 - pos) : qMin(0.0, left - 1.0 - pos);
        return horizontal ? QPointF(offset, 0) : QPointF(0, offset);
    }
};
}
#endif
