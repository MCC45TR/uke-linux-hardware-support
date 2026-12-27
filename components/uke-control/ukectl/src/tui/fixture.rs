// SPDX-License-Identifier: MIT

use super::Catalog;
use crate::strict_json::parse_strict;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

const MAX_SIZE: usize = 1024 * 1024;

#[derive(Debug, Eq, PartialEq)]
pub struct ResultRecord {
    pub output: String,
    pub error: String,
    pub status: u8,
    pub delay: Duration,
}

pub struct Fixture(BTreeMap<String, ResultRecord>);

impl Fixture {
    pub fn load(path: &Path, catalog: &Catalog) -> Result<Self, String> {
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path).map_err(|_| "Cannot read fixture")?;
        if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
            return Err("Fixture must be a regular file".into());
        }
        let mut bytes = Vec::new();
        file.take((MAX_SIZE + 1) as u64).read_to_end(&mut bytes).map_err(|_| "Cannot read fixture")?;
        if bytes.len() > MAX_SIZE {
            return Err("Fixture exceeds 1 MiB".into());
        }
        Self::parse(&bytes, catalog)
    }

    fn parse(bytes: &[u8], catalog: &Catalog) -> Result<Self, String> {
        let value = parse_strict(bytes, 40).map_err(|_| "Invalid TUI fixture schema")?;
        let root = value.as_object().filter(|_| value["schema"] == "org.uke.control.tui-fixture.v1")
            .ok_or("Invalid TUI fixture schema")?;
        let results = value["results"].as_object().ok_or("Invalid TUI fixture schema")?;
        if root.keys().any(|key| !matches!(key.as_str(), "schema" | "results")) {
            return Err("Unknown fixture field".into());
        }
        let mut records = BTreeMap::new();
        for (id, item) in results {
            catalog.action(id)?;
            records.insert(id.clone(), ResultRecord::parse(item)?);
        }
        Ok(Self(records))
    }

    pub fn result(&self, action: &str) -> Option<&ResultRecord> {
        self.0.get(action)
    }
}

impl ResultRecord {
    fn parse(value: &Value) -> Result<Self, String> {
        let fields = value.as_object().ok_or("Invalid fixture result")?;
        if fields.keys().any(|key| !matches!(key.as_str(), "data" | "stdout" | "stderr" | "status" | "delay_ms")) {
            return Err("Unknown fixture result field".into());
        }
        let output = match (fields.get("data"), fields.get("stdout")) {
            (Some(_), Some(_)) => return Err("Fixture data/stdout are mutually exclusive".into()),
            (Some(data), None) => {
                let mut data = data.clone();
                data.sort_all_objects();
                data.to_string()
            }
            (None, Some(out)) => out.as_str().ok_or("Fixture stdout must be text")?.into(),
            (None, None) => String::new(),
        };
        let error = fields.get("stderr").map(|error| error.as_str().ok_or("Fixture stderr must be text"))
            .transpose()?.unwrap_or_default().to_owned();
        let status = number(fields.get("status"), u8::MAX.into())? as u8;
        let delay = Duration::from_millis(number(fields.get("delay_ms"), 3000)?);
        Ok(Self { output, error, status, delay })
    }
}

fn number(value: Option<&Value>, maximum: u64) -> Result<u64, String> {
    let Some(value) = value else { return Ok(0); };
    value.as_f64().filter(|number| (0.0..=maximum as f64).contains(number) && number.fract() == 0.0)
        .map(|number| number as u64).ok_or_else(|| "Invalid fixture status/delay".into())
}
