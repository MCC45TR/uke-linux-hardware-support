// SPDX-License-Identifier: MIT

use super::Snapshot;

const BACKGROUND: u32 = 0x0b1018;
const WHITE: u32 = 0xe9eef5;
const DIM: u32 = 0x95a3b5;
const GREEN: u32 = 0x64dbaf;
const AMBER: u32 = 0xf0bd66;
const CENTER: i32 = 360;

pub(super) struct Screen {
    pub(super) pixels: Vec<u32>,
}

impl Screen {
    pub(super) const WIDTH: i32 = 720;
    pub(super) const HEIGHT: i32 = 480;

    pub(super) fn new() -> Self {
        Self { pixels: vec![BACKGROUND; (Self::WIDTH * Self::HEIGHT) as usize] }
    }

    fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        let left = x.clamp(0, Self::WIDTH) as usize;
        let right = x.saturating_add(width).clamp(0, Self::WIDTH) as usize;
        if left >= right { return; }
        for row in y.max(0)..y.saturating_add(height).min(Self::HEIGHT) {
            let offset = (row * Self::WIDTH) as usize;
            self.pixels[offset + left..offset + right].fill(color);
        }
    }

    fn text(&mut self, text: &str, y: i32, scale: i32, color: u32, center: i32) {
        let mut x = center - (text.len() as i32 * 6 * scale - scale) / 2;
        for character in text.bytes() {
            for (row, glyph) in glyph(character).iter().enumerate() {
                for column in 0..5 {
                    if *glyph & (1 << (4 - column)) != 0 {
                        self.rect(x + column * scale, y + row as i32 * scale, scale, scale, color);
                    }
                }
            }
            x += 6 * scale;
        }
    }

    pub(super) fn render(&mut self, snapshot: &Snapshot) {
        self.pixels.fill(BACKGROUND);
        let good_health = snapshot.health == b"Good";
        let color = if snapshot.valid && good_health { GREEN } else { AMBER };
        self.text("UKE", 16, 2, DIM, CENTER);
        self.rect(285, 61, 150, 190, DIM);
        self.rect(340, 49, 40, 12, DIM);
        self.rect(293, 69, 134, 174, BACKGROUND);
        if snapshot.valid {
            let fill = 160 * snapshot.percent / 100;
            self.rect(300, 236 - fill, 120, fill, color);
        }
        let percent = if snapshot.valid { format!("{}%", snapshot.percent) } else { "--%".into() };
        self.text(&percent, 270, 7, WHITE, CENTER);
        let adapter_drain = snapshot.input_known && snapshot.online && snapshot.power_uw.is_some_and(|power| power < 0);
        let state = if !snapshot.valid {
            "WAITING FOR BATTERY"
        } else if !good_health {
            "CHECK BATTERY"
        } else if adapter_drain {
            "ADAPTER - BATTERY DRAINING"
        } else {
            match snapshot.status.as_slice() {
                b"Charging" => "CHARGING",
                b"Full" => "FULL",
                b"Not charging" if snapshot.online => "NOT CHARGING",
                b"Discharging" => "DISCHARGING",
                _ => "STATUS UNKNOWN",
            }
        };
        self.text(state, 333, 2, color, CENTER);
        let net_charging = snapshot.valid && good_health && snapshot.input_known && snapshot.online
            && snapshot.status == b"Charging" && snapshot.power_uw.is_some_and(|power| power > 0);
        let time = snapshot.full_seconds.filter(|seconds| net_charging && *seconds > 0)
            .map_or_else(|| "-- MIN".into(), |seconds| format!("{} MIN", seconds.saturating_add(59) / 60));
        let power = snapshot.power_uw.filter(|_| snapshot.valid)
            .map_or_else(|| "-- W".into(), |power| format!("{}W", decimal(power / 100_000)));
        let temperature = snapshot.temperature_decic.filter(|_| snapshot.valid)
            .map_or_else(|| "-- C".into(), |temperature| format!("{}C", decimal(temperature)));
        self.text(&time, 390, 2, WHITE, 120);
        self.text(&power, 390, 2, WHITE, 360);
        self.text(&temperature, 390, 2, WHITE, 600);
        self.text("TO FULL", 416, 1, DIM, 120);
        self.text(if snapshot.power_estimated { "BATTERY ESTIMATE" } else { "BATTERY" }, 416, 1, DIM, 360);
        self.text("TEMP", 416, 1, DIM, 600);
        self.text("HOLD POWER TO START", 459, 1, DIM, CENTER);
    }
}

fn decimal(tenths: i64) -> String {
    let amount = tenths.unsigned_abs();
    let sign = if tenths < 0 { "-" } else { "" };
    format!("{sign}{}.{}", amount / 10, amount % 10)
}

fn glyph(character: u8) -> [u8; 7] {
    match character {
        b'A' => [14, 17, 17, 31, 17, 17, 17],
        b'B' => [30, 17, 17, 30, 17, 17, 30],
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'D' => [30, 17, 17, 17, 17, 17, 30],
        b'E' => [31, 16, 16, 30, 16, 16, 31],
        b'F' => [31, 16, 16, 30, 16, 16, 16],
        b'G' => [14, 17, 16, 23, 17, 17, 14],
        b'H' => [17, 17, 17, 31, 17, 17, 17],
        b'I' => [14, 4, 4, 4, 4, 4, 14],
        b'J' => [7, 2, 2, 2, 2, 18, 12],
        b'K' => [17, 18, 20, 24, 20, 18, 17],
        b'L' => [16, 16, 16, 16, 16, 16, 31],
        b'M' => [17, 27, 21, 21, 17, 17, 17],
        b'N' => [17, 25, 21, 19, 17, 17, 17],
        b'O' => [14, 17, 17, 17, 17, 17, 14],
        b'P' => [30, 17, 17, 30, 16, 16, 16],
        b'Q' => [14, 17, 17, 17, 21, 18, 13],
        b'R' => [30, 17, 17, 30, 20, 18, 17],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 17, 17, 14],
        b'V' => [17, 17, 17, 17, 17, 10, 4],
        b'W' => [17, 17, 17, 21, 21, 21, 10],
        b'X' => [17, 17, 10, 4, 10, 17, 17],
        b'Y' => [17, 17, 10, 4, 4, 4, 4],
        b'Z' => [31, 1, 2, 4, 8, 16, 31],
        b'0' => [14, 17, 19, 21, 25, 17, 14],
        b'1' => [4, 12, 4, 4, 4, 4, 14],
        b'2' => [14, 17, 1, 2, 4, 8, 31],
        b'3' => [30, 1, 1, 14, 1, 1, 30],
        b'4' => [2, 6, 10, 18, 31, 2, 2],
        b'5' => [31, 16, 16, 30, 1, 1, 30],
        b'6' => [14, 16, 16, 30, 17, 17, 14],
        b'7' => [31, 1, 2, 4, 8, 8, 8],
        b'8' => [14, 17, 17, 14, 17, 17, 14],
        b'9' => [14, 17, 17, 15, 1, 1, 14],
        b'%' => [17, 2, 2, 4, 8, 8, 17],
        b'-' => [0, 0, 0, 31, 0, 0, 0],
        b'.' => [0, 0, 0, 0, 0, 6, 6],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn charging() -> Snapshot {
        Snapshot {
            valid: true, input_known: true, online: true, power_estimated: true, percent: 80,
            status: b"Charging".to_vec(), health: b"Good".to_vec(), power_uw: Some(950_000),
            temperature_decic: None, full_seconds: None,
        }
    }

    #[test]
    fn charge_time_requires_positive_battery_flow_and_valid_telemetry() {
        let mut screen = Screen::new();
        let mut sample = charging();
        screen.render(&sample);
        let charging = screen.pixels.clone();
        sample.full_seconds = Some(600);
        screen.render(&sample);
        assert_ne!(charging, screen.pixels);
        for power in [None, Some(-950_000), Some(0)] {
            sample.power_uw = power;
            sample.full_seconds = Some(600);
            screen.render(&sample);
            let without_time = screen.pixels.clone();
            sample.full_seconds = None;
            screen.render(&sample);
            assert_eq!(screen.pixels, without_time);
        }
        sample.valid = false;
        sample.power_uw = Some(700_000);
        screen.render(&sample);
        let missing = screen.pixels.clone();
        sample.power_uw = None;
        screen.render(&sample);
        assert_eq!(screen.pixels, missing);
    }

    #[test]
    fn preserves_published_offline_charging_screen_pixels() {
        let Some(reference) = std::env::var_os("UKE_OFFLINE_SCREEN_REFERENCE") else { return; };
        let mut image = b"P6\n720 480\n255\n".to_vec();
        let mut screen = Screen::new();
        screen.render(&charging());
        for pixel in screen.pixels {
            image.extend([(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]);
        }
        assert!(image == std::fs::read(reference).unwrap(), "Rust screen differs from the published C++ screen");
        println!("Rust offline charge screen pixels match the published reference");
    }
}
