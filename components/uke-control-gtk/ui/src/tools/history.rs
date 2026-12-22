// SPDX-License-Identifier: MIT
use super::*;
use std::collections::HashMap;
type Sample = (u32, f64, u32);
fn samples() -> Option<Vec<Sample>> {
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()?;
    let call = |path: &str, interface: &str, name: &str, params: Option<&glib::Variant>| {
        bus.call_sync(
            Some("org.freedesktop.UPower"),
            path,
            interface,
            name,
            params,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            2500,
            gio::Cancellable::NONE,
        )
        .ok()
    };
    let paths = call(
        "/org/freedesktop/UPower",
        "org.freedesktop.UPower",
        "EnumerateDevices",
        None,
    )?
    .child_value(0);
    let device = "org.freedesktop.UPower.Device";
    for path in paths.iter() {
        let Some(p) = path
            .str()
            .filter(|s| s.starts_with("/org/freedesktop/UPower/devices/battery_"))
        else {
            continue;
        };
        let Some((props,)) = call(
            p,
            "org.freedesktop.DBus.Properties",
            "GetAll",
            Some(&(device,).to_variant()),
        )
        .and_then(|v| v.get::<(HashMap<String, glib::Variant>,)>()) else {
            continue;
        };
        if !["PowerSupply", "HasHistory"]
            .iter()
            .all(|k| props.get(*k).and_then(|v| v.get::<bool>()) == Some(true))
        {
            continue;
        }
        let Some((mut points,)) = call(
            p,
            device,
            "GetHistory",
            Some(&("charge", 86400u32, 720u32).to_variant()),
        )
        .and_then(|v| v.get::<(Vec<Sample>,)>()) else {
            continue;
        };
        points.truncate(2048);
        points.sort_by_key(|v| v.0);
        if !points.is_empty() {
            return Some(points);
        }
    }
    None
}
pub(super) fn append(body: &gtk::Box) {
    let status = label("Loading UPower history…");
    body.append(&status);
    let owner = body.downgrade();
    glib::spawn_future_local(async move {
        let Ok(Some(data)) = gio::spawn_blocking(samples).await else {
            return status.set_text("Battery history is unavailable.");
        };
        let Some(body) = owner.upgrade() else { return };
        status.set_text("Charge level over 24 hours · 0–100%");
        let chart = gtk::DrawingArea::builder().content_height(210).build();
        chart.set_draw_func(move |_, cr, w, h| {
            let now = glib::real_time() / 1_000_000;
            cr.set_source_rgba(0.5, 0.5, 0.5, 0.3);
            for i in 0..5 {
                let y = 2. + f64::from(i * (h - 4)) / 4.;
                cr.move_to(0., y);
                cr.line_to(w.into(), y)
            }
            let _ = cr.stroke();
            cr.set_source_rgb(0.15, 0.62, 0.64);
            cr.set_line_width(2.5);
            let mut last = 0;
            for &(t, level, state) in &data {
                let age = now - i64::from(t);
                if !(0..=86400).contains(&age) || state == 0 || !(0.0..=100.).contains(&level) {
                    last = 0;
                    continue;
                }
                let x = f64::from(w) * (1. - age as f64 / 86400.);
                let y = 2. + f64::from(h - 4) * (1. - level / 100.);
                if last == 0 || t <= last || t - last > 1800 {
                    cr.move_to(x, y);
                    cr.line_to(x + 1., y)
                } else {
                    cr.line_to(x, y)
                }
                last = t;
            }
            let _ = cr.stroke();
        });
        body.append(&chart)
    });
}
