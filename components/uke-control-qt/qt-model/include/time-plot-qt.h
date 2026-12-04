// SPDX-License-Identifier: MIT
#pragma once

#include <QtCore/QPointF>
#include <QtCore/QRectF>
#include <QtCore/QVariantMap>
#include <QtGui/QColor>
#include <QtGui/QHoverEvent>
#include <QtGui/QMouseEvent>
#include <QtGui/QPainter>
#include <QtQuick/QQuickPaintedItem>
#include <cstdint>
#include "rust/cxx.h"

namespace uq::chart {
void configure(QQuickPaintedItem &item);
void configure_history(QQuickPaintedItem &item);
void redraw(QQuickPaintedItem &item);
double width(const QQuickPaintedItem &item);
double height(const QQuickPaintedItem &item);
double take_hover_x(QHoverEvent &event);
double take_mouse_x(QMouseEvent &event);
QByteArray encode_report(const QVariantMap &report);
QString axis_number(double value);
QString time_label(double elapsed);
QString now_label();
QString cursor_label(double elapsed, double value);
QString history_time_label(std::int64_t epoch);
QPointF measure_labels(const QString &low, const QString &mid, const QString &high);
void prepare(QPainter &painter);
QColor foreground();
QColor history_foreground();
QColor accent();
QColor dimmed(const QColor &color);
double text_width(const QPainter &painter, const QString &label);
double line_height(const QPainter &painter);
QString elide(const QPainter &painter, const QString &label, double width);
void draw_line(QPainter &painter, const QColor &color, const QPointF &from, const QPointF &to, bool dashed);
void draw_label(QPainter &painter, const QColor &color, const QRectF &rect, const QString &text,
                bool right, bool middle);
void begin_series(QPainter &painter, const QRectF &area, const QColor &color, double pen_width, double clip_margin);
void draw_series(QPainter &painter, ::rust::Slice<const QPointF> points, bool mark_every_sample);
void end_series(QPainter &painter);
}
