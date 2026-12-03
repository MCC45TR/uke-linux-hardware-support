// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::ffi::{c_uint, OsString};

// libdisplay-info/cvt.h from libdisplay-info 0.3.
const REDUCED_BLANKING_V3: c_uint = 3;

#[repr(C)]
struct Options {
    red_blank_ver: c_uint,
    h_pixels: i32,
    v_lines: i32,
    ip_freq_rqd: f64,
    video_opt: bool,
    vblank: f64,
    additional_hblank: i32,
    early_vsync_rqd: bool,
    int_rqd: bool,
    margins_rqd: bool,
}

#[derive(Default)]
#[repr(C)]
struct Timing {
    act_pixel_freq: f64,
    total_active_pixels: f64,
    v_lines_rnd: f64,
    h_front_porch: f64,
    h_sync: f64,
    h_back_porch: f64,
    v_front_porch: f64,
    v_sync: f64,
    v_back_porch: f64,
    act_frame_rate: f64,
}

#[link(name = "display-info")]
unsafe extern "C" {
    fn di_cvt_compute(timing: *mut Timing, options: *const Options);
}

fn parse<T: std::str::FromStr>(value: &OsString, name: &str) -> Result<T, String> {
    value.to_str().filter(|text| !text.starts_with('+')).and_then(|text| text.parse().ok())
        .ok_or_else(|| format!("invalid {name}"))
}

fn axis(active: f64, front: f64, sync: f64, back: f64) -> Result<[u16; 4], String> {
    let values = [active, active + front, active + front + sync, active + front + sync + back];
    if active < 1.0 || front < 1.0 || sync < 1.0 || back < 1.0
        || !values[3].is_finite() || values[3] > f64::from(u16::MAX)
    {
        return Err("CVT-RB3 timing exceeds DRM mode-coordinate limits".into());
    }
    Ok(values.map(|value| value as u16))
}

fn axis_fields([active, sync_start, sync_end, total]: [u16; 4]) -> Value {
    json!({"active": active, "sync_start": sync_start, "sync_end": sync_end, "total": total})
}

pub fn rb3(args: &[OsString]) -> Result<Value, String> {
    let [width, height, refresh, extra @ ..] = args else {
        return Err("expected display cvt-rb3 WIDTH HEIGHT HZ [VBLANK_US [EXTRA_HBLANK]]".into());
    };
    if extra.len() > 2 {
        return Err("expected display cvt-rb3 WIDTH HEIGHT HZ [VBLANK_US [EXTRA_HBLANK]]".into());
    }
    let width = parse::<i32>(width, "width")?;
    let height = parse::<i32>(height, "height")?;
    let refresh = parse::<f64>(refresh, "refresh rate")?;
    let blanking = extra.first().map(|value| parse::<f64>(value, "vertical blanking")).transpose()?.unwrap_or(460.0);
    let padding = extra.get(1).map(|value| parse::<i32>(value, "extra horizontal blanking")).transpose()?.unwrap_or(0);
    let max_coordinate = i32::from(u16::MAX);
    if !(8..=max_coordinate).contains(&width) || !(1..=max_coordinate).contains(&height)
        || !refresh.is_finite() || refresh <= 0.0 || !blanking.is_finite()
        || blanking < 460.0 || blanking >= 1_000_000.0 / refresh || !(0..=120).contains(&padding)
        || padding % 8 != 0
    {
        return Err("invalid CVT-RB3 dimensions, refresh or blanking".into());
    }
    let options = Options {
        red_blank_ver: REDUCED_BLANKING_V3, h_pixels: width, v_lines: height,
        ip_freq_rqd: refresh, video_opt: false, vblank: blanking, additional_hblank: padding,
        early_vsync_rqd: false, int_rqd: false, margins_rqd: false,
    };
    let mut timing = Timing::default();
    // Both structures match the C layout. The library writes the result synchronously.
    unsafe { di_cvt_compute(&mut timing, &options) };
    let clock = (timing.act_pixel_freq * 1_000.0).round();
    if !clock.is_finite() || clock < 1.0 || clock > f64::from(i32::MAX) || !timing.act_frame_rate.is_finite() {
        return Err("CVT-RB3 pixel clock exceeds DRM mode limits".into());
    }
    let horizontal = axis(timing.total_active_pixels, timing.h_front_porch, timing.h_sync, timing.h_back_porch)?;
    let vertical = axis(timing.v_lines_rnd, timing.v_front_porch, timing.v_sync, timing.v_back_porch)?;
    let [h_active, h_start, h_end, h_total] = horizontal;
    let [v_active, v_start, v_end, v_total] = vertical;
    let mhz = clock / 1_000.0;
    let modeline = format!("Modeline \"{h_active}x{v_active}_{refresh:.3}_rb3\" {mhz:.3} \
        {h_active} {h_start} {h_end} {h_total} {v_active} {v_start} {v_end} {v_total} +HSync -VSync");
    Ok(json!({"standard": "CVT-RB3", "requested_width": width, "requested_refresh_hz": refresh,
        "refresh_hz": timing.act_frame_rate, "clock_khz": clock as u32, "horizontal": axis_fields(horizontal),
        "vertical": axis_fields(vertical), "modeline": modeline}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_libdisplay_info_c_layout() {
        use std::mem::{offset_of, size_of};
        assert_eq!(size_of::<Options>(), 48);
        assert_eq!(offset_of!(Options, ip_freq_rqd), 16);
        assert_eq!(offset_of!(Options, video_opt), 24);
        assert_eq!(offset_of!(Options, vblank), 32);
        assert_eq!(offset_of!(Options, additional_hblank), 40);
        assert_eq!(offset_of!(Options, margins_rqd), 46);
        assert_eq!(size_of::<Timing>(), 80);
        assert_eq!(offset_of!(Timing, act_frame_rate), 72);
    }

    #[test]
    fn computes_modes_and_rejects_invalid_input_and_drm_coordinate_overflow() {
        let mode = |words: &[&str]| rb3(&words.iter().map(OsString::from).collect::<Vec<_>>());
        let base = mode(&["1920", "1080", "60"]).unwrap();
        let padded = mode(&["1920", "1080", "60", "500", "16"]).unwrap();
        assert_eq!(base["horizontal"]["active"], 1920);
        assert_eq!(base["vertical"]["active"], 1080);
        assert!(base["modeline"].as_str().unwrap().starts_with("Modeline \"1920x1080_60.000_rb3\" "));
        assert_eq!(padded["horizontal"]["total"].as_u64().unwrap(), base["horizontal"]["total"].as_u64().unwrap() + 16);
        assert!(padded["vertical"]["total"].as_u64().unwrap() > base["vertical"]["total"].as_u64().unwrap());
        for words in [["65535", "1080", "60"], ["+1920", "1080", "60"], ["1920", "1080", "NaN"], ["1920", "1080", "3000"]] {
            assert!(mode(&words).is_err());
        }
        assert!(mode(&["1920", "1080", "60", "460", "7"]).is_err());
    }
}
