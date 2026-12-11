// SPDX-License-Identifier: MIT

mod screen;
mod policy;
mod sampler;
mod input;
mod entry;
mod locale;
mod text;

pub use entry::run;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Snapshot {
    valid: bool,
    input_known: bool,
    online: bool,
    power_estimated: bool,
    percent: i32,
    status: Vec<u8>,
    health: Vec<u8>,
    power_uw: Option<i64>,
    temperature_decic: Option<i64>,
    full_seconds: Option<i64>,
    stamp: SourceStamp,
    source: Option<ChargeSource>,
    limits: ChargeLimits,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct SourceStamp {
    instance: u64,
    generation: u32,
    firmware: u32,
    source: u32,
    reserved: u32,
}

impl From<crate::battery_collector::Epoch> for SourceStamp {
    fn from(epoch: crate::battery_collector::Epoch) -> Self {
        Self {
            instance: epoch.instance, generation: epoch.generation, firmware: epoch.firmware,
            source: epoch.source, reserved: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct ChargeLimits {
    lower: Option<u8>,
    upper: Option<u8>,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ChargeSource {
    Sdp = 1,
    Dcp,
    Cdp,
    Aca,
    TypeC,
    Pd,
    PdDrp,
    Pps,
    Hvdcp,
    Hvdcp3,
    Hvdcp3Plus,
    Hvdcp3ClassB,
}

impl ChargeSource {
    fn from_id(id: u8) -> Option<Self> {
        [Self::Sdp, Self::Dcp, Self::Cdp, Self::Aca, Self::TypeC, Self::Pd, Self::PdDrp, Self::Pps,
            Self::Hvdcp, Self::Hvdcp3, Self::Hvdcp3Plus, Self::Hvdcp3ClassB]
            .into_iter().find(|source| *source as u8 == id)
    }

    fn from_usb_type(text: &[u8]) -> Option<Self> {
        let mut words = text.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty());
        let active = words.clone().find_map(|word| word.strip_prefix(b"[")?.strip_suffix(b"]"))
            .or_else(|| {
                let first = words.next()?;
                words.next().is_none().then_some(first)
            })?;
        match active {
            b"SDP" => Some(Self::Sdp),
            b"DCP" => Some(Self::Dcp),
            b"CDP" => Some(Self::Cdp),
            b"ACA" => Some(Self::Aca),
            b"C" | b"Type-C" => Some(Self::TypeC),
            b"PD" => Some(Self::Pd),
            b"PD_DRP" => Some(Self::PdDrp),
            b"PD_PPS" | b"PPS" => Some(Self::Pps),
            b"HVDCP" => Some(Self::Hvdcp),
            b"HVDCP_3" => Some(Self::Hvdcp3),
            b"HVDCP_3P5" => Some(Self::Hvdcp3Plus),
            b"HVDCP_3_CLASSB" => Some(Self::Hvdcp3ClassB),
            _ => None,
        }
    }
}
