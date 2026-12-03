// SPDX-License-Identifier: MIT

use serde::Serialize;
use std::str::FromStr;

#[derive(Default)]
pub(crate) struct PdContract {
    generation: u64,
    status_ns: u64,
    pdos_ns: u64,
    raw: Option<(u32, u32)>,
    fixed: Option<FixedSupply>,
}

#[derive(Clone, Copy)]
struct FixedSupply {
    voltage_uv: u32,
    operating_ua: u32,
    maximum_ua: u32,
}

const SCHEMA_ERROR: &str = "pd_contract_schema_invalid";

fn next<T: FromStr>(fields: &mut std::str::SplitAsciiWhitespace<'_>) -> Result<T, &'static str> {
    fields.next().and_then(|field| field.parse().ok()).ok_or(SCHEMA_ERROR)
}

impl PdContract {
    pub(crate) fn parse(input: &[u8], now: u64) -> Result<Self, &'static str> {
        if input.len() > 512 || input.contains(&0) {
            return Err("pd_contract_size_invalid");
        }
        if !input.iter().all(|byte| byte.is_ascii_digit() || matches!(*byte, b' ' | b'\n' | b'\t')) {
            return Err(SCHEMA_ERROR);
        }
        let text = std::str::from_utf8(input).map_err(|_| SCHEMA_ERROR)?;
        let mut fields = text.split_ascii_whitespace();
        let version: u32 = next(&mut fields)?;
        let generation: u64 = next(&mut fields)?;
        let status_ns: u64 = next(&mut fields)?;
        let pdos_ns: u64 = next(&mut fields)?;
        let valid: u32 = next(&mut fields)?;
        let rdo: u32 = next(&mut fields)?;
        let pdo: u32 = next(&mut fields)?;
        let index: u32 = next(&mut fields)?;
        let count: u32 = next(&mut fields)?;
        if fields.next().is_some() || version != 1 || valid > 1 || count > 7 {
            return Err(SCHEMA_ERROR);
        }
        let valid = valid == 1 && generation != 0 && status_ns != 0 && pdos_ns >= status_ns && pdos_ns <= now
            && index != 0 && index <= count && index == (rdo >> 28 & 7) && pdo != 0;
        let raw = valid.then_some((pdo, rdo));
        let fixed = raw.and_then(|(pdo, rdo)| Self::fixed_supply(pdo, rdo));
        Ok(Self { generation, status_ns, pdos_ns, raw, fixed })
    }

    fn fixed_supply(pdo: u32, rdo: u32) -> Option<FixedSupply> {
        if pdo >> 30 != 0 || rdo & (1 << 27) != 0 {
            return None;
        }
        let scale = |field| (field & 1023) * 10_000;
        let voltage_uv = (pdo >> 10 & 1023) * 50_000;
        let operating_ua = scale(rdo >> 10);
        let maximum_ua = scale(rdo);
        let advertised_ua = scale(pdo);
        if voltage_uv == 0 || operating_ua == 0 || operating_ua > maximum_ua || maximum_ua > advertised_ua {
            return None;
        }
        Some(FixedSupply { voltage_uv, operating_ua, maximum_ua })
    }

    pub(crate) fn report(&self) -> impl Serialize {
        #[derive(Serialize)]
        struct Report {
            available: bool,
            source: &'static str,
            electrical_measurement: bool,
            negotiated_revision: Option<u32>,
            status_generation: u64,
            status_received_boottime_ns: u64,
            pdo_received_boottime_ns: u64,
            pdo: Option<u32>,
            rdo: Option<u32>,
            fixed_supply_decoded: bool,
            voltage_uv: Option<u32>,
            operating_current_ua: Option<u32>,
            maximum_current_ua: Option<u32>,
            contract_operating_power_uw: Option<u64>,
            physical_acceptance: bool,
        }
        Report {
            available: self.raw.is_some(),
            source: "ucsi_firmware_cache",
            electrical_measurement: false,
            negotiated_revision: None,
            status_generation: self.generation,
            status_received_boottime_ns: self.status_ns,
            pdo_received_boottime_ns: self.pdos_ns,
            pdo: self.raw.map(|(pdo, _)| pdo),
            rdo: self.raw.map(|(_, rdo)| rdo),
            fixed_supply_decoded: self.fixed.is_some(),
            voltage_uv: self.fixed.map(|supply| supply.voltage_uv),
            operating_current_ua: self.fixed.map(|supply| supply.operating_ua),
            maximum_current_ua: self.fixed.map(|supply| supply.maximum_ua),
            contract_operating_power_uw: self.fixed.map(|supply| {
                u64::from(supply.voltage_uv) * u64::from(supply.operating_ua) / 1_000_000
            }),
            physical_acceptance: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_only_bound_current_fixed_supply_with_current_firmware_metadata() {
        let pdo = (180u32 << 10) | 300;
        let rdo = (1u32 << 28) | (200 << 10) | 250;
        let row = |p, r| format!("1 3 100 101 1 {r} {p} 1 1\n");
        let parse = |p, r, now| PdContract::parse(row(p, r).as_bytes(), now).unwrap();
        let decoded = parse(pdo, rdo, 102);
        assert_eq!(serde_json::to_string(&decoded.report()).unwrap(), format!(concat!(
            "{{\"available\":true,\"source\":\"ucsi_firmware_cache\",\"electrical_measurement\":false,",
            "\"negotiated_revision\":null,\"status_generation\":3,\"status_received_boottime_ns\":100,",
            "\"pdo_received_boottime_ns\":101,\"pdo\":{},\"rdo\":{},\"fixed_supply_decoded\":true,",
            "\"voltage_uv\":9000000,\"operating_current_ua\":2000000,\"maximum_current_ua\":2500000,",
            "\"contract_operating_power_uw\":18000000,\"physical_acceptance\":false}}"
        ), pdo, rdo));
        assert!(parse(pdo, rdo, 100).raw.is_none());
        let giveback = parse(pdo, rdo | (1 << 27), 102);
        assert!(giveback.raw.is_some() && giveback.fixed.is_none());
        assert!(parse(pdo | (3 << 30), rdo, 102).fixed.is_none());
        assert!(parse((180 << 10) | 100, rdo, 102).fixed.is_none());
        assert!(parse(pdo, rdo ^ (1 << 28), 102).raw.is_none());
    }

    #[test]
    fn rejects_malformed_pd_cache_schema_and_reports_absent_data_as_null() {
        let invalid: &[&[u8]] = &[
            b"", b"1 3 100 101 1 0 0 1 8\n", b"1 3 100 101 1 -1 0 1 1\n",
            b"1 3 100 101 1 4294967296 0 1 1\n", b"1 3 100 101 1 0 0 1 1 extra\n",
            b"1 3 100 101 1 1 1 1 1\r\n", b"1 3 100 101 1 1 1 1 1\0", &[b'1'; 513],
        ];
        for input in invalid {
            assert!(PdContract::parse(input, 102).is_err());
        }
        let unavailable = PdContract::parse(b"1 3 100 0 0 0 0 0 0\n", 102).unwrap();
        assert!(unavailable.raw.is_none());
        let output = serde_json::to_string(&unavailable.report()).unwrap();
        assert!(output.contains("\"pdo\":null,\"rdo\":null"));
        assert!(output.contains("\"operating_current_ua\":null"));
    }
}
