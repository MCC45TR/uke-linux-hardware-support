// SPDX-License-Identifier: MIT

use crate::plot::{Area, Plot};
use core::pin::Pin;
use cxx_qt::{casting::Upcast, CxxQtType, Initialize};
use cxx_qt_lib::{QColor, QMap, QMapPair_QString_QVariant, QPointF, QRectF, QString};

type Report = QMap<QMapPair_QString_QVariant>;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++Qt" {
        include!(<QtQuick/QQuickPaintedItem>);
        #[qobject]
        type QQuickPaintedItem;
    }

    unsafe extern "C++" {
        include!(<QtGui/QHoverEvent>);
        type QHoverEvent;
        include!(<QtGui/QMouseEvent>);
        type QMouseEvent;
        include!(<QtGui/QPainter>);
        type QPainter;
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;
        include!("cxx-qt-lib/qcolor.h");
        type QColor = cxx_qt_lib::QColor;
        include!("cxx-qt-lib/qmap.h");
        type QMap_QString_QVariant = cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant>;
        include!("cxx-qt-lib/qpointf.h");
        type QPointF = cxx_qt_lib::QPointF;
        include!("cxx-qt-lib/qrectf.h");
        type QRectF = cxx_qt_lib::QRectF;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[namespace = "uq::chart"]
    unsafe extern "C++" {
        include!("uke-control-qt-model/time-plot-qt.h");

        fn configure(item: Pin<&mut QQuickPaintedItem>);
        fn configure_history(item: Pin<&mut QQuickPaintedItem>);
        fn redraw(item: Pin<&mut QQuickPaintedItem>);
        fn width(item: &QQuickPaintedItem) -> f64;
        fn height(item: &QQuickPaintedItem) -> f64;
        fn take_hover_x(event: Pin<&mut QHoverEvent>) -> f64;
        fn take_mouse_x(event: Pin<&mut QMouseEvent>) -> f64;
        fn encode_report(report: &QMap_QString_QVariant) -> QByteArray;
        fn axis_number(value: f64) -> QString;
        fn time_label(elapsed: f64) -> QString;
        fn now_label() -> QString;
        fn cursor_label(elapsed: f64, value: f64) -> QString;
        fn history_time_label(epoch: i64) -> QString;
        fn measure_labels(low: &QString, mid: &QString, high: &QString) -> QPointF;
        fn prepare(painter: Pin<&mut QPainter>);
        fn foreground() -> QColor;
        fn history_foreground() -> QColor;
        fn accent() -> QColor;
        fn dimmed(color: &QColor) -> QColor;
        fn text_width(painter: &QPainter, label: &QString) -> f64;
        fn line_height(painter: &QPainter) -> f64;
        fn elide(painter: &QPainter, label: &QString, width: f64) -> QString;
        fn draw_line(painter: Pin<&mut QPainter>, color: &QColor, from: &QPointF, to: &QPointF, dashed: bool);
        fn draw_label(painter: Pin<&mut QPainter>, color: &QColor, rect: &QRectF, text: &QString, right: bool, middle: bool);
        fn begin_series(painter: Pin<&mut QPainter>, area: &QRectF, color: &QColor, pen_width: f64, clip_margin: f64);
        fn draw_series(painter: Pin<&mut QPainter>, points: &[QPointF], mark_every_sample: bool);
        fn end_series(painter: Pin<&mut QPainter>);
    }

    extern "RustQt" {
        #[qobject]
        #[base = QQuickPaintedItem]
        #[qproperty(QMap_QString_QVariant, report, READ, WRITE = set_report, NOTIFY = report_changed)]
        #[qproperty(QColor, foreground, READ, WRITE = set_foreground, NOTIFY = colours_changed)]
        #[qproperty(QColor, accent, READ, WRITE = set_accent, NOTIFY = colours_changed)]
        #[qproperty(QString, cursor, READ, NOTIFY = cursor_changed)]
        type TimePlot = super::TimePlotState;

        #[cxx_name = "setReport"]
        fn set_report(self: Pin<&mut TimePlot>, report: &QMap_QString_QVariant);
        #[cxx_name = "setForeground"]
        fn set_foreground(self: Pin<&mut TimePlot>, value: &QColor);
        #[cxx_name = "setAccent"]
        fn set_accent(self: Pin<&mut TimePlot>, value: &QColor);

        #[qsignal]
        #[cxx_name = "reportChanged"]
        fn report_changed(self: Pin<&mut TimePlot>);
        #[qsignal]
        #[cxx_name = "coloursChanged"]
        fn colours_changed(self: Pin<&mut TimePlot>);
        #[qsignal]
        #[cxx_name = "cursorChanged"]
        fn cursor_changed(self: Pin<&mut TimePlot>);

        #[cxx_override]
        unsafe fn paint(self: Pin<&mut TimePlot>, painter: *mut QPainter);
        #[cxx_override]
        #[cxx_name = "hoverMoveEvent"]
        unsafe fn hover_move(self: Pin<&mut TimePlot>, event: *mut QHoverEvent);
        #[cxx_override]
        #[cxx_name = "mousePressEvent"]
        unsafe fn mouse_press(self: Pin<&mut TimePlot>, event: *mut QMouseEvent);

        #[qobject]
        #[base = QQuickPaintedItem]
        #[qproperty(QMap_QString_QVariant, report, READ, WRITE = set_history_report, NOTIFY = history_report_changed)]
        #[qproperty(QColor, foreground, READ, WRITE = set_history_foreground, NOTIFY = history_colours_changed)]
        #[qproperty(QColor, accent, READ, WRITE = set_history_accent, NOTIFY = history_colours_changed)]
        type HistoryPlot = super::HistoryPlotState;

        #[cxx_name = "setReport"]
        fn set_history_report(self: Pin<&mut HistoryPlot>, report: &QMap_QString_QVariant);
        #[cxx_name = "setForeground"]
        fn set_history_foreground(self: Pin<&mut HistoryPlot>, value: &QColor);
        #[cxx_name = "setAccent"]
        fn set_history_accent(self: Pin<&mut HistoryPlot>, value: &QColor);
        #[qsignal]
        #[cxx_name = "reportChanged"]
        fn history_report_changed(self: Pin<&mut HistoryPlot>);
        #[qsignal]
        #[cxx_name = "coloursChanged"]
        fn history_colours_changed(self: Pin<&mut HistoryPlot>);
        #[cxx_override]
        #[cxx_name = "paint"]
        unsafe fn paint_history(self: Pin<&mut HistoryPlot>, painter: *mut QPainter);
    }

    impl cxx_qt::Initialize for TimePlot {}
    impl cxx_qt::Initialize for HistoryPlot {}
}

fn paint_segments(mut painter: Pin<&mut ffi::QPainter>, plot: &Plot, area: Area, mark_every_sample: bool) {
    let mut points = Vec::new();
    for segment in plot.coordinates(area) {
        points.clear();
        points.extend(segment.map(|(x, y)| QPointF::new(x, y)));
        ffi::draw_series(painter.as_mut(), &points, mark_every_sample);
    }
}

#[derive(Default)]
pub struct TimePlotState {
    report: Report,
    plot: Option<Plot>,
    foreground: QColor,
    accent: QColor,
    cursor: QString,
    cursor_time: Option<f64>,
}

impl Initialize for ffi::TimePlot {
    fn initialize(self: Pin<&mut Self>) {
        ffi::configure(self.upcast_pin());
    }
}

impl ffi::TimePlot {
    fn area(&self, labels: &[QString; 3]) -> Area {
        let extents = ffi::measure_labels(&labels[0], &labels[1], &labels[2]);
        Area::new(ffi::width(self.upcast()), ffi::height(self.upcast()), extents.x(), extents.y())
    }

    fn set_report(mut self: Pin<&mut Self>, report: &Report) {
        let document = serde_json::from_slice(ffi::encode_report(report).as_slice()).ok();
        let mut state = self.as_mut().rust_mut();
        state.report = report.clone();
        state.plot = document.as_ref().map(Plot::read);
        ffi::redraw(self.as_mut().upcast_pin());
        self.report_changed();
    }

    fn set_foreground(mut self: Pin<&mut Self>, value: &QColor) {
        if value.is_valid() && *value != self.rust().foreground {
            self.as_mut().rust_mut().foreground = value.clone();
            ffi::redraw(self.as_mut().upcast_pin());
            self.colours_changed();
        }
    }

    fn set_accent(mut self: Pin<&mut Self>, value: &QColor) {
        if value.is_valid() && *value != self.rust().accent {
            self.as_mut().rust_mut().accent = value.clone();
            ffi::redraw(self.as_mut().upcast_pin());
            self.colours_changed();
        }
    }

    fn inspect(mut self: Pin<&mut Self>, x: f64) {
        let position = self.rust().plot.as_ref().and_then(|plot| {
            let area = self.area(&plot.labels().map(ffi::axis_number));
            let point = plot.nearest((x - area.left) / area.width)?;
            Some((point.time, ffi::cursor_label(plot.elapsed(point), point.value)))
        });
        let mut state = self.as_mut().rust_mut();
        let (time, label) = position.map_or_else(|| (None, QString::default()), |(time, label)| (Some(time), label));
        state.cursor_time = time;
        state.cursor = label;
        ffi::redraw(self.as_mut().upcast_pin());
        self.cursor_changed();
    }

    // Qt calls with a live event on the GUI thread for the duration of the virtual call.
    unsafe fn hover_move(self: Pin<&mut Self>, event: *mut ffi::QHoverEvent) {
        if let Some(event) = unsafe { event.as_mut() } {
            self.inspect(ffi::take_hover_x(unsafe { Pin::new_unchecked(event) }));
        }
    }

    unsafe fn mouse_press(self: Pin<&mut Self>, event: *mut ffi::QMouseEvent) {
        if let Some(event) = unsafe { event.as_mut() } {
            self.inspect(ffi::take_mouse_x(unsafe { Pin::new_unchecked(event) }));
        }
    }

    // Qt holds the GUI thread while painting and lends its active painter to this call.
    unsafe fn paint(self: Pin<&mut Self>, painter: *mut ffi::QPainter) {
        let state = self.rust();
        let Some(plot) = state.plot.as_ref().filter(|plot| plot.drawable()) else { return };
        let Some(painter) = (unsafe { painter.as_mut() }) else { return };
        let mut painter = unsafe { Pin::new_unchecked(painter) };
        let foreground = if state.foreground.is_valid() { state.foreground.clone() } else { ffi::foreground() };
        let accent = if state.accent.is_valid() { state.accent.clone() } else { ffi::accent() };
        ffi::prepare(painter.as_mut());
        let grid = ffi::dimmed(&foreground);
        let labels = plot.labels().map(ffi::axis_number);
        let area = self.area(&labels);
        let label_height = ffi::line_height(&painter);
        for (i, label) in labels.iter().enumerate() {
            let y = area.y(i as f64 / 2.0);
            ffi::draw_line(painter.as_mut(), &grid, &QPointF::new(area.left, y), &QPointF::new(area.right(), y), false);
            let rect = QRectF::new(0.0, y - label_height / 2.0, area.left - 7.0, label_height);
            ffi::draw_label(painter.as_mut(), &foreground, &rect, label, true, true);
        }
        let now = ffi::now_label();
        let right_width = ffi::text_width(&painter, &now);
        let label_width = (area.width - right_width - 8.0).max(0.0);
        let label_y = area.bottom() + 6.0;
        let ago = ffi::elide(&painter, &ffi::time_label(plot.span()), label_width);
        let left_label = QRectF::new(area.left, label_y, label_width, label_height);
        let right_label = QRectF::new(area.right() - right_width, label_y, right_width, label_height);
        ffi::draw_label(painter.as_mut(), &foreground, &left_label, &ago, false, false);
        ffi::draw_label(painter.as_mut(), &foreground, &right_label, &now, true, false);

        let clip = QRectF::new(area.left, area.top, area.width, area.height);
        ffi::begin_series(painter.as_mut(), &clip, &accent, 2.5, 2.0);
        paint_segments(painter.as_mut(), plot, area, false);
        if let Some(x) = state.cursor_time.and_then(|time| plot.cursor_x(area, time)) {
            ffi::draw_line(painter.as_mut(), &foreground, &QPointF::new(x, area.top), &QPointF::new(x, area.bottom()), true);
        }
        ffi::end_series(painter);
    }
}

#[derive(Default)]
pub struct HistoryPlotState {
    report: Report,
    plot: Option<Plot>,
    foreground: QColor,
    accent: QColor,
}

impl Initialize for ffi::HistoryPlot {
    fn initialize(self: Pin<&mut Self>) {
        ffi::configure_history(self.upcast_pin());
    }
}

impl ffi::HistoryPlot {
    fn set_history_report(mut self: Pin<&mut Self>, report: &Report) {
        if *report == self.rust().report {
            return;
        }
        let document = serde_json::from_slice(ffi::encode_report(report).as_slice()).ok();
        let mut state = self.as_mut().rust_mut();
        state.report = report.clone();
        state.plot = document.as_ref().map(Plot::battery_history);
        ffi::redraw(self.as_mut().upcast_pin());
        self.history_report_changed();
    }

    fn set_history_foreground(mut self: Pin<&mut Self>, value: &QColor) {
        if value.is_valid() && *value != self.rust().foreground {
            self.as_mut().rust_mut().foreground = value.clone();
            ffi::redraw(self.as_mut().upcast_pin());
            self.history_colours_changed();
        }
    }

    fn set_history_accent(mut self: Pin<&mut Self>, value: &QColor) {
        if value.is_valid() && *value != self.rust().accent {
            self.as_mut().rust_mut().accent = value.clone();
            ffi::redraw(self.as_mut().upcast_pin());
            self.history_colours_changed();
        }
    }

    // Qt lends its active painter and synchronizes the chart state during paint.
    unsafe fn paint_history(self: Pin<&mut Self>, painter: *mut ffi::QPainter) {
        let Some(painter) = (unsafe { painter.as_mut() }) else { return };
        let mut painter = unsafe { Pin::new_unchecked(painter) };
        let state = self.rust();
        let foreground = if state.foreground.is_valid() { state.foreground.clone() } else { ffi::history_foreground() };
        let item: &ffi::QQuickPaintedItem = self.as_ref().get_ref().upcast();
        let area = Area::battery_history(ffi::width(item), ffi::height(item));
        ffi::prepare(painter.as_mut());
        let grid = ffi::dimmed(&foreground);
        for (fraction, label) in [(0.0, "0%"), (0.5, "50%"), (1.0, "100%")] {
            let y = area.y(fraction);
            ffi::draw_line(painter.as_mut(), &grid, &QPointF::new(area.left, y), &QPointF::new(area.right(), y), false);
            let rect = QRectF::new(0.0, y - 10.0, 36.0, 20.0);
            ffi::draw_label(painter.as_mut(), &foreground, &rect, &QString::from(label), true, true);
        }
        let Some(plot) = state.plot.as_ref().filter(|plot| plot.drawable()) else { return };
        let (start, end) = plot.epoch_endpoints();
        let label_y = area.bottom() + 8.0;
        let left_label = QRectF::new(area.left, label_y, 110.0, 24.0);
        let right_label = QRectF::new(area.right() - 110.0, label_y, 110.0, 24.0);
        ffi::draw_label(painter.as_mut(), &foreground, &left_label, &ffi::history_time_label(start), false, false);
        ffi::draw_label(painter.as_mut(), &foreground, &right_label, &ffi::history_time_label(end), true, false);
        let accent = if state.accent.is_valid() { state.accent.clone() } else { ffi::accent() };
        let clip = QRectF::new(area.left, area.top, area.width, area.height);
        ffi::begin_series(painter.as_mut(), &clip, &accent, 2.0, 3.0);
        paint_segments(painter.as_mut(), plot, area, true);
        ffi::end_series(painter);
    }
}
