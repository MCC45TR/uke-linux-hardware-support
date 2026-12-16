// SPDX-License-Identifier: MIT
//! One draft shared with the two accessible spin buttons. Never apply a value
//! from a drag. The existing client still validates and reviews the request.
use super::{tr, Widget};
use adw::{glib::translate::from_glib_none, gtk, prelude::*};
use std::{cell::Cell, rc::Rc};

const PAD: f64 = 18.0;

fn percent(x: f64, width: i32, rtl: bool) -> f64 {
    let fraction = ((x - PAD) / (width as f64 - 2.0 * PAD).max(1.0)).clamp(0.0, 1.0);
    50.0 + 50.0 * if rtl { 1.0 - fraction } else { fraction }
}

fn limit(first: bool, proposed: f64, other: f64) -> f64 {
    if first {
        proposed.round().clamp(50.0, (other - 1.0).min(95.0))
    } else {
        proposed.round().clamp((other + 1.0).max(55.0), 100.0)
    }
}

fn slider(start: &gtk::SpinButton, end: &gtk::SpinButton) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_height(52)
        .hexpand(true)
        .tooltip_text(tr(
            "Drag to adjust the charging range",
            "Şarj aralığını ayarlamak için sürükleyin",
        ))
        .build();
    area.set_cursor_from_name(Some("pointer"));
    for (spin, peer, first) in [(start, end, true), (end, start, false)] {
        let peer = peer.downgrade();
        let weak = area.downgrade();
        spin.connect_value_changed(move |spin| {
            if let (Some(peer), Some(area)) = (peer.upgrade(), weak.upgrade()) {
                let next = limit(first, spin.value(), peer.value());
                if next != spin.value() {
                    spin.set_value(next);
                }
                area.queue_draw();
            }
        });
    }
    let (left, right) = (start.clone(), end.clone());
    area.set_draw_func(move |widget, ctx, width, height| {
        let full = width as f64 - PAD * 2.0;
        if full <= 0.0 {
            return;
        }
        let x = |v: f64| {
            PAD + full
                * if widget.direction() == gtk::TextDirection::Rtl {
                    (100.0 - v) / 50.0
                } else {
                    (v - 50.0) / 50.0
                }
        };
        let mid = height as f64 / 2.0;
        let style = widget.style_context();
        let fg = style.color();
        let accent = style.lookup_color("accent_bg_color").unwrap_or(fg);
        let (a, b) = (x(left.value()), x(right.value()));
        ctx.set_line_cap(gtk::cairo::LineCap::Round);
        ctx.set_line_width(6.0);
        ctx.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, 0.22);
        ctx.move_to(PAD, mid);
        ctx.line_to(PAD + full, mid);
        let _ = ctx.stroke();
        ctx.set_source_rgb(
            accent.red() as f64,
            accent.green() as f64,
            accent.blue() as f64,
        );
        ctx.move_to(a, mid);
        ctx.line_to(b, mid);
        let _ = ctx.stroke();
        for pos in [a, b] {
            ctx.arc(pos, mid, 10.0, 0.0, std::f64::consts::TAU);
            let _ = ctx.fill();
        }
    });
    let (start, end) = (start.clone(), end.clone());
    let active = Cell::new(false);
    let update = Rc::new(move |gesture: &gtk::GestureDrag, x: f64, begin: bool| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        let value = percent(
            x,
            widget.width(),
            widget.direction() == gtk::TextDirection::Rtl,
        );
        if begin {
            active.set(value <= (start.value() + end.value()) / 2.0);
        }
        if active.get() {
            start.set_value(limit(true, value, end.value()));
        } else {
            end.set_value(limit(false, value, start.value()));
        }
    });
    let drag = gtk::GestureDrag::new();
    let begin = update.clone();
    drag.connect_drag_begin(move |g, x, _| begin(g, x, true));
    drag.connect_drag_update(move |g, dx, _| {
        if let Some((x, _)) = g.start_point() {
            update(g, x + dx, false);
        }
    });
    area.add_controller(drag);
    area
}

/// # Safety
/// All three widgets must be live on the main GTK thread.
#[no_mangle]
pub unsafe extern "C" fn uke_gtk_limits(body: *mut Widget, start: *mut Widget, end: *mut Widget) {
    if body.is_null() || start.is_null() || end.is_null() || adw::init().is_err() {
        return;
    }
    let widget = |p| -> gtk::Widget { from_glib_none(p) };
    if let (Ok(body), Ok(start), Ok(end)) = (
        widget(body).downcast::<gtk::Box>(),
        widget(start).downcast::<gtk::SpinButton>(),
        widget(end).downcast::<gtk::SpinButton>(),
    ) {
        body.append(&slider(&start, &end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clamp_at_both_handles() {
        for start in 50..=95 {
            for end in (start + 1).max(55)..=100 {
                for proposed in 0..=110 {
                    let a = limit(true, proposed as f64, end as f64);
                    let b = limit(false, proposed as f64, start as f64);
                    assert!((50.0..=95.0).contains(&a) && a < end as f64);
                    assert!((55.0..=100.0).contains(&b) && b > start as f64);
                }
            }
        }
        assert_eq!(percent(-10.0, 200, false), 50.0);
        assert_eq!(percent(-10.0, 200, true), 100.0);
        assert_eq!(percent(100.0, 200, true), 75.0);
        assert_eq!(percent(1400.0, 200, false), 100.0);
    }
}
