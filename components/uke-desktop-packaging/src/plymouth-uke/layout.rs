// SPDX-License-Identifier: GPL-2.0-or-later
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Output {
    pub width: i32,
    pub height: i32,
    pub mmw: i32,
    pub mmh: i32,
    pub internal: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
#[derive(Default, Debug, Copy, Clone)]
#[repr(C)]
pub struct Layout {
    pub logo: Rect,
    pub fedora: Rect,
    pub bar: Rect,
    pub font: i32,
    pub label_y: i32,
}
pub fn density(
    w: i32,
    h: i32,
    scale: i32,
    rot: bool,
    outputs: &[Output],
) -> Option<(f64, f64, bool)> {
    if w <= 0 || h <= 0 || !(1..=16).contains(&scale) {
        return None;
    }
    let mut result = None;
    for o in outputs {
        let (x, y, m, n) = if rot {
            (o.height, o.width, o.mmh, o.mmw)
        } else {
            (o.width, o.height, o.mmw, o.mmh)
        };
        if x / scale != w || y / scale != h {
            continue;
        }
        if !(10..=10000).contains(&m) || !(10..=10000).contains(&n) {
            return None;
        }
        let d = (
            x as f64 / (scale * m) as f64,
            y as f64 / (scale * n) as f64,
            o.internal,
        );
        if let Some((px, py, panel)) = result {
            if f64::abs(px - d.0) > 0.001 || f64::abs(py - d.1) > 0.001 || panel != d.2 {
                return None;
            }
        }
        result = Some(d);
    }
    result
}
// SimpleDRM can report no dimensions during the handover to MSM. Match
// the native O82 mode in either orientation, including integer scale rounding.
// This is presentation geometry only. Never use it to route private prompts.
pub fn splash_layout(
    w: i32,
    h: i32,
    scale: i32,
    drm: Option<(f64, f64, bool)>,
    brand: i32,
    aspect: f64,
    large: bool,
) -> Layout {
    let native = (1..=4).contains(&scale)
        && brand != 0
        && !matches!(drm, Some((_, _, false)))
        && w.max(h) == 3200 / scale
        && w.min(h) == 2136 / scale;
    if !native {
        return layout(w, h, drm, aspect, large);
    }
    // panel-xiaomi-o82.c specifies 237 x 158 mm. Use the same physical
    // pitch through rotation and connector discovery.
    let pitch = 3200. / (237. * scale as f64);
    let mut p = layout(w, h, Some((pitch, pitch, true)), aspect, large);
    if brand == 1 {
        // Exactly one source pixel per panel pixel. The padded canvas is
        // divisible by every native integer scale, avoiding a second resize.
        p.logo.w = 312 / scale;
        p.logo.h = 96 / scale;
        p.logo.x = (w - p.logo.w) / 2;
        p.logo.y = h / 2 - 96 / scale;
    }
    p
}

pub fn layout(w: i32, h: i32, d: Option<(f64, f64, bool)>, aspect: f64, large: bool) -> Layout {
    let (x, y, _) = d.unwrap_or((96. / 25.4, 96. / 25.4, false));
    let fit = 1f64
        .min(w as f64 / (50. * x))
        .min(h as f64 / (if large { 94. } else { 78. } * y));
    let px = |mm: f64| ((x * mm * fit).round() as i32).max(1);
    let py = |mm: f64| ((y * mm * fit).round() as i32).max(1);
    let center = |y, w2, h| Rect {
        x: (w - w2) / 2,
        y,
        w: w2,
        h,
    };
    let logo_h = py(23. * aspect.clamp(0.05, 1.));
    let bar = center(h / 2 + py(14.), px(44.), py(if large { 1.7 } else { 1.2 }));
    Layout {
        logo: center(h / 2 - py(3.5) - logo_h / 2, px(23.), logo_h),
        fedora: center(
            h - py(3.) - py(32. * 120. / 427.),
            px(32.),
            py(32. * 120. / 427.),
        ),
        bar,
        font: py(if large { 4.6 } else { 3.5 }),
        label_y: bar.y + bar.h + py(2.),
    }
}
#[test]
fn scales() {
    let panel = Output {
        width: 3200,
        height: 2136,
        mmw: 237,
        mmh: 158,
        internal: true,
    };
    let hdmi = Output {
        width: 3840,
        height: 2160,
        mmw: 952,
        mmh: 536,
        internal: false,
    };
    for o in [panel, hdmi] {
        for scale in 1..=3 {
            for rot in [true, false] {
                let (w, h) = if rot {
                    (o.height / scale, o.width / scale)
                } else {
                    (o.width / scale, o.height / scale)
                };
                let d = density(w, h, scale, rot, &[panel, hdmi]).unwrap();
                let p = layout(w, h, Some(d), 1., false);
                assert!((p.logo.w as f64 - 23. * d.0).abs() <= 0.51);
                assert!((p.logo.h as f64 - 23. * d.1).abs() <= 0.51);
                assert!((p.bar.w as f64 - 44. * d.0).abs() <= 0.51);
                assert_eq!(d.2, o.internal);
            }
        }
    }
    for extra in [
        Output { mmw: 0, ..panel },
        Output { mmw: 952, ..panel },
        Output {
            internal: false,
            ..panel
        },
    ] {
        assert_eq!(density(3200, 2136, 1, false, &[panel, extra]), None)
    }
    assert!(density(3200, 2136, 0, false, &[panel]).is_none());
    assert!(density(3200, 2136, 1, false, &[panel, panel]).is_some());
    let p = layout(320, 200, None, 1., true);
    assert!(p.logo.x > 0 && p.logo.y > 0 && p.label_y < p.fedora.y)
}

#[test]
fn poco_handover() {
    for scale in 1..=4 {
        for (w, h) in [(3200, 2136), (2136, 3200)] {
            let rect = |drm| splash_layout(w / scale, h / scale, scale, drm, 1, 96. / 312., false);
            let early = rect(None);
            let native = rect(Some((
                3200. / 237. / scale as f64,
                2136. / 158. / scale as f64,
                true,
            )));
            assert_eq!(early.logo, native.logo);
            assert_eq!(early.bar, native.bar);
            assert_eq!((native.logo.w * scale, native.logo.h * scale), (312, 96));
            assert!((native.logo.y * scale + 96 - h / 2).abs() <= 1);
            assert_ne!(rect(Some((1., 1., false))).logo, native.logo);
        }
    }
    assert_eq!(
        splash_layout(3200, 2136, 1, None, 0, 1., false).logo,
        layout(3200, 2136, None, 1., false).logo
    );
}
