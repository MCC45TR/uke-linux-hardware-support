// SPDX-License-Identifier: MIT

use super::locale::translate as tr;
use super::text::Text;
use super::{ChargeLimits, ChargeSource, Snapshot};

const BACKGROUND: u32 = 0x0b1018;
const WHITE: u32 = 0xe9eef5;
const DIM: u32 = 0x95a3b5;
const GREEN: u32 = 0x64dbaf;
const AMBER: u32 = 0xf0bd66;
const CENTER: i32 = 360;

pub(super) struct Screen {
    pub(super) pixels: Vec<u32>,
    language: Option<&'static str>,
}

impl Screen {
    pub(super) const WIDTH: i32 = 720;
    pub(super) const HEIGHT: i32 = 480;

    pub(super) fn new(language: Option<&'static str>) -> Self {
        Self { pixels: vec![BACKGROUND; (Self::WIDTH * Self::HEIGHT) as usize], language }
    }

    fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        for row in y..y + height {
            let offset = (row * Self::WIDTH + x) as usize;
            self.pixels[offset..offset + width as usize].fill(color);
        }
    }

    pub(super) fn render(&mut self, snapshot: &Snapshot) {
        self.pixels.fill(BACKGROUND);
        let good_health = snapshot.health == b"Good";
        let color = if snapshot.valid && good_health { GREEN } else { AMBER };
        self.rect(300, 48, 120, 154, DIM);
        self.rect(344, 38, 32, 10, DIM);
        self.rect(306, 54, 108, 142, BACKGROUND);
        if snapshot.valid {
            let fill = 132 * snapshot.percent / 100;
            self.rect(311, 191 - fill, 98, fill, color);
        }
        let Some(mut text) = Text::new(&mut self.pixels, Self::WIDTH, Self::HEIGHT, self.language) else { return; };
        text.line("Uke", 10, 21, DIM, CENTER, 670);
        let percent = if snapshot.valid { format!("{}%", snapshot.percent) } else { "—%".into() };
        text.line(&percent, 206, 55, WHITE, CENTER, 670);
        let adapter_drain = snapshot.input_known && snapshot.online && snapshot.power_uw.is_some_and(|power| power < 0);
        let state = if !snapshot.valid {
            tr(c"Waiting for battery")
        } else if !good_health {
            tr(c"Check battery")
        } else if adapter_drain {
            tr(c"Connected, battery discharging")
        } else {
            match snapshot.status.as_slice() {
                b"Charging" => tr(c"Charging"),
                b"Full" => tr(c"Full"),
                b"Not charging" if snapshot.online => tr(c"Not charging"),
                b"Discharging" => tr(c"Discharging"),
                _ => tr(c"Battery status unknown"),
            }
        };
        text.line(state, 274, 26, color, CENTER, 670);

        if snapshot.valid {
            if let Some(source) = snapshot.source {
                text.line(source_name(source), 308, 20, WHITE, 190, 310);
            }
            if let Some(limits) = limits_text(snapshot.limits) {
                text.line(&limits, 308, 20, WHITE, 530, 310);
            }
        }

        let power = snapshot.power_uw.filter(|_| snapshot.valid)
            .map_or_else(|| "— W".into(), |power| format!("{} W", decimal(power / 100_000)));
        let temperature = snapshot.temperature_decic.filter(|_| snapshot.valid)
            .map_or_else(|| "— °C".into(), |temperature| format!("{} °C", decimal(temperature)));
        text.line(&remaining_time(snapshot, good_health), 349, 26, WHITE, 120, 218);
        text.line(&power, 349, 26, WHITE, 360, 218);
        text.line(&temperature, 349, 26, WHITE, 600, 218);
        text.line(tr(c"Time remaining"), 382, 19, DIM, 120, 218);
        text.line(tr(c"Battery power"), 382, 19, DIM, 360, 218);
        text.line(tr(c"Temperature"), 382, 19, DIM, 600, 218);
        text.line(tr(c"Hold and release Volume Up to start"), 423, 21, WHITE, CENTER, 670);
        text.line(tr(c"Press Power to wake the screen"), 450, 17, DIM, CENTER, 670);
    }
}

fn source_name(source: ChargeSource) -> &'static str {
    match source {
        ChargeSource::Sdp => "USB SDP",
        ChargeSource::Dcp => "USB DCP",
        ChargeSource::Cdp => "USB CDP",
        ChargeSource::Aca => "USB ACA",
        ChargeSource::TypeC => "USB-C",
        ChargeSource::Pd => "USB PD",
        ChargeSource::PdDrp => "USB PD (DRP)",
        ChargeSource::Pps => "USB PD (PPS)",
        ChargeSource::Hvdcp => "HVDCP",
        ChargeSource::Hvdcp3 => "HVDCP 3",
        ChargeSource::Hvdcp3Plus => "HVDCP 3+",
        ChargeSource::Hvdcp3ClassB => "HVDCP 3 (Class B)",
    }
}

fn limits_text(limits: ChargeLimits) -> Option<String> {
    match (limits.lower, limits.upper) {
        (Some(lower), Some(upper)) => Some(tr(c"Charge limits {lower}%–{upper}%")
            .replace("{lower}", &lower.to_string()).replace("{upper}", &upper.to_string())),
        (Some(lower), None) => Some(tr(c"Start at {lower}%").replace("{lower}", &lower.to_string())),
        (None, Some(upper)) => Some(tr(c"Stop at {upper}%").replace("{upper}", &upper.to_string())),
        (None, None) => None,
    }
}

fn remaining_time(snapshot: &Snapshot, good_health: bool) -> String {
    let net_charging = snapshot.valid && good_health && snapshot.input_known && snapshot.online
        && snapshot.status == b"Charging" && snapshot.power_uw.is_some_and(|power| power > 0);
    let Some(seconds) = snapshot.full_seconds.filter(|seconds| net_charging && *seconds > 0) else {
        return "—".into();
    };
    let minutes = seconds.saturating_add(59) / 60;
    if minutes < 60 {
        return tr(c"{minutes} min").replace("{minutes}", &minutes.to_string());
    }
    tr(c"{hours} h {minutes} min")
        .replace("{hours}", &(minutes / 60).to_string()).replace("{minutes}", &(minutes % 60).to_string())
}

fn decimal(tenths: i64) -> String {
    let magnitude = tenths.unsigned_abs();
    let sign = if tenths < 0 { "−" } else { "" };
    format!("{sign}{}.{}", magnitude / 10, magnitude % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_hours_and_minutes_only_while_net_charging() {
        let mut sample = Snapshot {
            valid: true, input_known: true, online: true, percent: 80, status: b"Charging".to_vec(),
            health: b"Good".to_vec(), power_uw: Some(950_000), full_seconds: Some(2616),
            ..Snapshot::default()
        };
        assert_eq!(remaining_time(&sample, true), "44 min");
        sample.full_seconds = Some(3601);
        assert_eq!(remaining_time(&sample, true), "1 h 1 min");
        for power in [None, Some(-950_000), Some(0)] {
            sample.power_uw = power;
            assert_eq!(remaining_time(&sample, true), "—");
        }
    }

    #[test]
    fn shapes_unicode_into_the_existing_drm_pixel_format() {
        let mut screen = Screen::new(None);
        let mut text = Text::new(&mut screen.pixels, Screen::WIDTH, Screen::HEIGHT, Some("tr")).unwrap();
        text.line("Şarj oluyor", 20, 26, WHITE, CENTER, 670);
        drop(text);
        assert!(screen.pixels.iter().any(|pixel| pixel & 0xffffff != BACKGROUND));
    }
}
