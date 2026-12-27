// SPDX-License-Identifier: MIT
#include "uke-control-qt-model/time-plot-qt.h"

#include <KLocalizedString>
#include <QDateTime>
#include <QEvent>
#include <QFontMetricsF>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocale>
#include <QPalette>
#include <algorithm>

namespace uq::chart {
namespace {
class PaletteUpdates final : public QObject {
public:
    explicit PaletteUpdates(QQuickPaintedItem &item) : QObject(&item) {
        item.installEventFilter(this);
    }
private:
    bool eventFilter(QObject *target, QEvent *event) override {
        if (event->type() == QEvent::ApplicationPaletteChange || event->type() == QEvent::PaletteChange)
            static_cast<QQuickPaintedItem *>(target)->update();
        return false;
    }
};
}

void configure(QQuickPaintedItem &item) {
    item.setAntialiasing(true);
    new PaletteUpdates(item);
    item.setAcceptHoverEvents(true);
    item.setAcceptedMouseButtons(Qt::LeftButton);
}

void configure_history(QQuickPaintedItem &item) {
    item.setAntialiasing(true);
    new PaletteUpdates(item);
}

void redraw(QQuickPaintedItem &item) { item.update(); }
double width(const QQuickPaintedItem &item) { return item.width(); }
double height(const QQuickPaintedItem &item) { return item.height(); }

double take_hover_x(QHoverEvent &event) {
    event.accept();
    return event.position().x();
}

double take_mouse_x(QMouseEvent &event) {
    event.accept();
    return event.position().x();
}

QByteArray encode_report(const QVariantMap &report) {
    return QJsonDocument(QJsonObject::fromVariantMap(report)).toJson(QJsonDocument::Compact);
}

QString axis_number(double value) { return QLocale().toString(value, 'g', 4); }
QString time_label(double elapsed) { return i18n("%1 s ago", QLocale().toString(elapsed, 'f', 0)); }
QString now_label() { return i18n("Now"); }
QString cursor_label(double elapsed, double value) {
    return i18n("%1 s ago · %2", QLocale().toString(elapsed, 'f', 1), QLocale().toString(value, 'f', 2));
}

QString history_time_label(std::int64_t epoch) {
    return QDateTime::fromSecsSinceEpoch(epoch).toString(QLocale().timeFormat(QLocale::ShortFormat));
}

QPointF measure_labels(const QString &low, const QString &mid, const QString &high) {
    const QFontMetricsF metrics(QGuiApplication::font());
    return {std::max({metrics.horizontalAdvance(low), metrics.horizontalAdvance(mid),
                      metrics.horizontalAdvance(high)}), metrics.height()};
}

void prepare(QPainter &painter) {
    painter.setFont(QGuiApplication::font());
    painter.setRenderHint(QPainter::Antialiasing);
}

QColor foreground() { return QGuiApplication::palette().color(QPalette::Text); }
QColor history_foreground() { return QGuiApplication::palette().color(QPalette::Active, QPalette::WindowText); }
QColor accent() { return QGuiApplication::palette().color(QPalette::Highlight); }

QColor dimmed(const QColor &color) {
    auto grid = color;
    grid.setAlpha(64);
    return grid;
}

double text_width(const QPainter &painter, const QString &label) { return painter.fontMetrics().horizontalAdvance(label); }
double line_height(const QPainter &painter) { return painter.fontMetrics().height(); }
QString elide(const QPainter &painter, const QString &label, double width) {
    return painter.fontMetrics().elidedText(label, Qt::ElideRight, int(width));
}

void draw_line(QPainter &painter, const QColor &color, const QPointF &from, const QPointF &to, bool dashed) {
    painter.setPen(dashed ? QPen(color, 1.0, Qt::DashLine) : QPen(color));
    painter.drawLine(from, to);
}

void draw_label(QPainter &painter, const QColor &color, const QRectF &rect, const QString &text,
                bool right, bool middle) {
    auto alignment = Qt::Alignment(right ? Qt::AlignRight : Qt::AlignLeft);
    if (middle)
        alignment |= Qt::AlignVCenter;
    painter.setPen(color);
    painter.drawText(rect, alignment, text);
}

void begin_series(QPainter &painter, const QRectF &area, const QColor &color, double pen_width, double clip_margin) {
    painter.save();
    painter.setClipRect(area.adjusted(-clip_margin, -clip_margin, clip_margin, clip_margin));
    painter.setPen(QPen(color, pen_width));
    painter.setBrush(color);
}

void draw_series(QPainter &painter, ::rust::Slice<const QPointF> points, bool mark_every_sample) {
    if (points.size() > 1)
        painter.drawPolyline(points.data(), int(points.size()));
    if (mark_every_sample || points.size() == 1)
        for (const auto &point : points)
            painter.drawEllipse(point, 2.5, 2.5);
}

void end_series(QPainter &painter) { painter.restore(); }
}
