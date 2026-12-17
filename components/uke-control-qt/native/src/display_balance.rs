// SPDX-License-Identifier: MIT

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;

const PARAMETER: &str = "/sys/module/panel_xiaomi_o82/parameters/white_balance";
const ENABLE: &str = "/sys/module/panel_xiaomi_o82/parameters/ambient_white_balance";
const BOARD: &str = "/sys/firmware/devicetree/base/compatible";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhiteBalance {
    pub red: u8,
    pub blue: u8,
    pub automatic: bool,
    pub strength: u8,
}

impl WhiteBalance {
    pub fn parse(value: &str) -> io::Result<Self> {
        fn invalid() -> io::Error {
            io::Error::new(io::ErrorKind::InvalidData, "Invalid display white balance")
        }
        let mut fields = value.trim_end().split(',');
        let mut percent = || {
            fields.next().and_then(|field| field.parse::<u8>().ok())
                .filter(|&value| value <= 100).ok_or_else(invalid)
        };
        let red = percent()?;
        let blue = percent()?;
        let automatic = match fields.next() {
            Some("0") => false,
            Some("1") => true,
            _ => return Err(invalid()),
        };
        let strength = fields.next().and_then(|field| field.parse::<u8>().ok())
            .filter(|&value| value <= 100).ok_or_else(invalid)?;
        if fields.next().is_some() {
            return Err(invalid());
        }
        Ok(Self { red, blue, automatic, strength })
    }

    // The tray expresses the difference as 0 (cool) .. 100 (neutral)
    // .. 200 (warm). Preserve the common reduction set in Display.
    pub fn set_warmth(&mut self, position: u8) -> io::Result<()> {
        let common = self.red.min(self.blue);
        if position.abs_diff(100) > 100 - common {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.red = common + 100u8.saturating_sub(position);
        self.blue = common + position.saturating_sub(100);
        Ok(())
    }

    pub fn argument(self) -> String {
        format!("{},{},{},{}", self.red, self.blue, u8::from(self.automatic), self.strength)
    }

    pub fn frontend_value(self) -> i32 {
        i32::from(self.red) | (i32::from(self.blue) << 8) |
            (i32::from(self.strength) << 16) | (i32::from(self.automatic) << 24)
    }
}

pub fn read_settings(file: &File) -> io::Result<WhiteBalance> {
    let mut contents = String::new();
    file.take(25).read_to_string(&mut contents)?;
    if contents.len() == 25 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "White balance input too long"));
    }
    WhiteBalance::parse(&contents)
}

pub fn fitted() -> io::Result<()> {
    let compatible = fs::read(BOARD)?;
    let board = |name: &[u8]| compatible.split(|&byte| byte == 0).any(|entry| entry == name);
    if !board(b"xiaomi,uke") || !board(b"qcom,sm7675") || fs::read_to_string(ENABLE)?.trim() != "Y" {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "Fitted Uke white balance unavailable"));
    }
    Ok(())
}

pub fn current() -> io::Result<WhiteBalance> {
    read_settings(&File::open(PARAMETER)?)
}

pub fn apply(settings: WhiteBalance) -> io::Result<()> {
    let mut parameter = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW).open(PARAMETER)?;
    parameter.write_all(format!("{}\n", settings.argument()).as_bytes())?;
    if current()? != settings {
        return Err(io::Error::other("The panel did not retain its white balance setting"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_independent_manual_channels_and_automatic_strength() {
        let balance = WhiteBalance::parse("12,48,1,73\n").unwrap();
        assert_eq!(balance, WhiteBalance { red: 12, blue: 48, automatic: true, strength: 73 });
        assert_eq!(balance.argument(), "12,48,1,73");
        assert_eq!(balance.frontend_value(), 0x0149300c);
        assert!(!WhiteBalance::parse("0,100,0,0").unwrap().automatic);
    }

    #[test]
    fn warmth_preserves_common_reduction_and_automatic_settings() {
        let mut balance = WhiteBalance::parse("12,48,1,73").unwrap();
        for (position, expected) in [(100, "12,12,1,73"), (12, "100,12,1,73"), (188, "12,100,1,73"),
                                     (136, "12,48,1,73")] {
            balance.set_warmth(position).unwrap();
            assert_eq!(balance.argument(), expected);
        }
        for position in [0, 11, 189, 201, 255] {
            assert!(balance.set_warmth(position).is_err());
            assert_eq!(balance.argument(), "12,48,1,73");
        }
    }

    #[test]
    fn rejects_missing_extra_and_out_of_range_fields() {
        for value in ["0,0,1", "0,0,1,100,0", "0,0,2,100", "0,0,1,101", "101,0,1,100",
            "0,101,1,100", "-1,0,1,100", "0,0,true,100", "0,0,1,100\n0,0,1,99"] {
            assert!(WhiteBalance::parse(value).is_err(), "{value}");
        }
    }
}
