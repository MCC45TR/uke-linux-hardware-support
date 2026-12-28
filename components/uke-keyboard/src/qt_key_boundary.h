// SPDX-License-Identifier: MIT
#ifndef UKE_KEYBOARD_QT_KEY_BOUNDARY_H
#define UKE_KEYBOARD_QT_KEY_BOUNDARY_H
#include <QtCore/QPointer>
#include <QtQuick/QQuickItem>
#include <array>
#include <cmath>
#include <memory>

namespace uke {
// Treat the touch surface as a set of overlapping scales. The two halves
// never teach each other. A well sampled key can depart from the regional
// estimate, but a few accidental taps cannot pull a whole row with it.
class TapBias {
    struct Moment {
        float mean = 0, variance = 0;
        void add(qreal value, int count) {
            const auto delta = value - mean;
            const auto step = count > 6 ? qBound(-0.16, delta, 0.16) : delta;
            mean += step / count;
            variance += (delta * delta * (1.0 - 1.0 / count) - variance) / count;
        }
    };
    struct Cell {
        Moment x, y;
        int count = 0;
        void add(QPointF offset) {
            count = qMin(count + 1, 24);
            x.add(offset.x(), count);
            y.add(offset.y(), count);
        }
        void refine(bool horizontal, qreal &value, qreal &confidence) const {
            if (count < 8)
                return;
            const auto &axis = horizontal ? x : y;
            const qreal consistency = qBound(0.0, 1.0 - axis.variance / 0.0225, 1.0);
            const qreal weight = consistency * qMin(1.0, (count - 7) / 5.0);
            const auto significant = axis.mean * axis.mean * count >= 4 * axis.variance;
            value += weight * ((significant ? axis.mean : 0) - value);
            confidence += weight * (1 - confidence);
        }
    };
    struct Address {
        int half, region, key;
    };
    struct Map {
        std::array<Cell, 2> halves;
        std::array<Cell, 8> regions;
        std::array<Cell, 128> cells;
        void add(Address at, QPointF value) {
            halves[at.half].add(value);
            regions[at.region].add(value);
            cells[at.key].add(value);
        }
        void estimate(Address at, bool horizontal, qreal &value, qreal &confidence) const {
            halves[at.half].refine(horizontal, value, confidence);
            regions[at.region].refine(horizontal, value, confidence);
            cells[at.key].refine(horizontal, value, confidence);
        }
    };
    // One touch-only map plus two maps for independently confirmed SAR levels.
    // No key labels, words, contact history or hardware samples go to disk.
    struct Bank {
        QString context;
        QSizeF size;
        std::array<Map, 3> maps{};
    };
    // Keep the three most recently used layouts, including orientation
    // and floating size. The common single-layout case allocates one bank.
    std::array<std::unique_ptr<Bank>, 3> banks;
    QString context;
    void select(const QSizeF &size) {
        for (int i = 0; i < int(banks.size()); ++i) {
            if (banks[i] && banks[i]->size == size && banks[i]->context == context) {
                for (; i > 0; --i)
                    banks[i].swap(banks[i - 1]);
                return;
            }
        }
        banks[2] = std::move(banks[1]);
        banks[1] = std::move(banks[0]);
        banks[0] = std::make_unique<Bank>();
        banks[0]->context = context;
        banks[0]->size = size;
    }
    QRectF surface;
    Address target{};
    int grip = 0;
    QPointF origin, offset;
    ulong began = 0;
    bool pending = false;

    Address address(QPointF center) const {
        const int x = qBound(0, int(16 * (center.x() - surface.x()) / surface.width()), 15);
        const int y = qBound(0, int(8 * (center.y() - surface.y()) / surface.height()), 7);
        return {x / 8, (y / 4) * 4 + x / 4, y * 16 + x};
    }

public:
    void cancel() { pending = false; }
    void setContext(const QString &name) {
        cancel();
        context = name;
        surface = {};
    }

    void begin(QQuickItem *root, const QRectF &box, QPointF pos, ulong timestamp, int level = 0) {
        pending = false;
        if (!root) {
            *this = {};
            return;
        }
        const auto area = root->mapRectToScene(QRectF(QPointF(), root->size()));
        if (!area.isEmpty() && area.size() != surface.size())
            select(area.size());
        surface = area;
        grip = level >= 1 && level <= 2 ? level : 0;
        if (surface.isEmpty() || box.width() < 12 || box.height() < 12)
            return;
        const auto delta = pos - box.center();
        offset = {delta.x() / box.width(), delta.y() / box.height()};
        if (qAbs(offset.x()) > 0.29 || qAbs(offset.y()) > 0.29)
            return;
        target = address(box.center());
        origin = pos;
        began = timestamp;
        pending = true;
    }

    bool observe(QPointF pos, ulong timestamp, bool released) {
        if (!pending)
            return false;
        const auto drift = pos - origin;
        if (timestamp - began > 240 || QPointF::dotProduct(drift, drift) > 36) {
            pending = false;
        } else if (released) {
            pending = false;
            if (timestamp - began < 16)
                return false;
            banks[0]->maps[0].add(target, offset);
            if (grip)
                banks[0]->maps[grip].add(target, offset);
            return true;
        }
        return false;
    }

    // Equal-variance Gaussian touch likelihoods put the MAP decision
    // surface at midpoint + learned offset + sigma² / pitch * log(Pa/Pb).
    // Smooth local counts toward equal priors, then combine fresh next-key
    // evidence. A sparse history alone cannot overturn an ordinary press.
    qreal posteriorShift(const QRectF &a, const QRectF &b, qreal unit, qreal diameter,
                         qreal learned, int votesA, int votesB) const {
        if (surface.isEmpty())
            return learned;
        const auto &cells = banks[0]->maps[0].cells;
        const int ca = cells[address(a.center()).key].count;
        const int cb = cells[address(b.center()).key].count;
        const qreal local = ca + cb >= 12 ? std::log((ca + 24.) / (cb + 24.)) : 0;
        const qreal context = std::log((2. + votesA) / (2. + votesB));
        const qreal sigma = qBound(0.17, 0.17 + 0.08 * diameter / unit, 0.25);
        const qreal prior = qBound(-1.5, unit * sigma * sigma * (context + local), 1.5);
        const qreal limit = qMin(4.0, unit * 0.08);
        return qBound(-limit, learned + prior, limit);
    }

    qreal correction(bool horizontal, qreal unit, const QRectF &a, const QRectF &b) const {
        if (surface.isEmpty())
            return 0;
        qreal sum = 0, total = 0;
        for (auto center : {a.center(), b.center()}) {
            const auto at = address(center);
            qreal value = 0, confidence = 0;
            banks[0]->maps[0].estimate(at, horizontal, value, confidence);
            if (grip)
                banks[0]->maps[grip].estimate(at, horizontal, value, confidence);
            sum += value * confidence;
            total += confidence;
        }
        // Shrink uncertain estimates toward the geometric midpoint. A shift
        // moves one shared seam, so enlarging both neighbours is impossible.
        const qreal bias = sum / qMax(1.0, total);
        const qreal limit = qMin(4.0, unit * 0.08);
        return qAbs(bias) < 0.035 ? 0 : qBound(-limit, bias * unit * 0.55, limit);
    }
};

// Resolve only a shared edge of two printable keys. Neither key text nor
// previous user input is retained. Geometry is in Qt scene coordinates.
struct KeyBoundary {
    QPointer<QQuickItem> low, high;
    QPointF start;
    bool horizontal = true;
    qreal left = 0, right = 0, radius = 0;
    qreal bias = 0;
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

    bool locate(QQuickItem *layout, QPointF center, QSizeF ellipse, TapBias *profile = nullptr,
                ulong timestamp = 0, int grip = 0, const QString &predictions = {}) {
        *this = {};
        auto *hit = keyAt(layout, center);
        const auto bounds = hit ? box(hit) : QRectF();
        if (profile) {
            profile->begin(layout, bounds, center, timestamp, grip);
            if (hit && !ellipse.isEmpty() && (ellipse.width() > 1.5 * bounds.width()
                || ellipse.height() > 1.5 * bounds.height())) {
                profile->cancel();
                return false;
            }
        }
        if (!layout || (hit && bounds.adjusted(5, 5, -5, -5).contains(center)))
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
            const auto diameter = ellipse.isEmpty() ? 0.0 : (x ? ellipse.width() : ellipse.height());
            if (!qIsFinite(diameter) || diameter < 0 || diameter > 1.5 * unit)
                continue;
            // Where no major/minor axes are reported, rely on key pitch.
            // Bound the uncertainty even for very broad contacts.
            qreal shift = 0;
            if (profile) {
                const auto votes = [&predictions](QQuickItem *item) {
                    if (predictions.isEmpty())
                        return 0;
                    const auto label = item->property("text").toString();
                    return label.size() == 1 ? int(predictions.count(label[0])) : 0;
                };
                shift = profile->posteriorShift(r, s, unit, diameter,
                    profile->correction(x, unit, r, s), votes(a), votes(b));
            }
            const qreal band = qBound(1.0, qMax(0.055 * unit, diameter * 0.20) + qAbs(shift),
                                      qMin(5.0, unit * 0.12));
            if (begin < end - 0.01 || begin - end > qMin(6.0, unit * 0.22)
                || p < end - band || p > begin + band
                || across < (x ? qMax(r.top(), s.top()) : qMax(r.left(), s.left())) + band
                || across > (x ? qMin(r.bottom(), s.bottom()) : qMin(r.right(), s.right())) - band)
                continue;
            if (profile)
                profile->cancel();
            low = a;
            high = b;
            start = center;
            horizontal = x;
            left = end;
            right = begin;
            radius = band;
            bias = shift;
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
        const qreal estimate = pos - bias + (qAbs(along) > qAbs(across) ? along * 0.7 : 0);
        const bool higher = qAbs(estimate - midpoint) < 0.5 ? pos >= midpoint : estimate > midpoint;
        // Move the initial hit just inside the chosen key. Leave subsequent
        // samples untouched for glide, long presses and alternative selection.
        const qreal offset = higher ? qMax(0.0, right + 1.0 - pos) : qMin(0.0, left - 1.0 - pos);
        return horizontal ? QPointF(offset, 0) : QPointF(0, offset);
    }
};
}
#endif
