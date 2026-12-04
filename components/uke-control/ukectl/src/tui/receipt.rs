// SPDX-License-Identifier: MIT

use super::{Mode, Parameters, Review};
use crate::actions::validate_receipt_path;
use serde_json::{json, Value};
use std::fs::{OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

#[derive(Debug)]
pub struct Entry {
    action_id: String,
    parameters: Parameters,
    pub output: Vec<u8>,
    pub error: Vec<u8>,
    pub status: i32,
    pub running: bool,
    pub cancelled: bool,
    pub timed_out: bool,
    pub truncated: bool,
    pub elapsed_ms: u64,
}

impl Entry {
    pub fn new(review: &Review) -> Self {
        Self {
            action_id: review.action_id().to_owned(),
            parameters: review.values().clone(),
            output: Vec::new(),
            error: Vec::new(),
            status: -1,
            running: true,
            cancelled: false,
            timed_out: false,
            truncated: false,
            elapsed_ms: 0,
        }
    }

    pub fn action_id(&self) -> &str { &self.action_id }
    pub fn parameters(&self) -> &Parameters { &self.parameters }

    fn receipt(&self) -> Value {
        json!({
            "schema": "org.uke.control.client-receipt.v1",
            "application_version": env!("CARGO_PKG_VERSION"),
            "action_id": self.action_id,
            "exit_status": self.status,
            "running": self.running,
            "cancelled": self.cancelled,
            "timed_out": self.timed_out,
            "truncated": self.truncated,
            "elapsed_ms": self.elapsed_ms,
            "output": String::from_utf8_lossy(&self.output),
            "stderr": String::from_utf8_lossy(&self.error),
            "physical_acceptance": null,
            "parameters": self.parameters,
        })
    }

    pub fn save(&self, path: &str, mode: Mode) -> Result<(), String> {
        if mode != Mode::Live {
            return Err("Saving is disabled".into());
        }
        validate_receipt_path(path)?;
        if self.running {
            return Err("Cannot save an unfinished result".into());
        }
        let data = format!("{}\n", self.receipt());
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600)
            .custom_flags(libc::O_NOFOLLOW).open(path)
            .map_err(|error| format!("Cannot create a new private result file: {error}"))?;
        file.set_permissions(Permissions::from_mode(0o600)).map_err(|_| "Cannot protect the result file")?;
        file.write_all(data.as_bytes()).map_err(|_| "Result write incomplete; retain the private partial file")?;
        file.sync_all().map_err(|_| "Result synchronization failed; retain the private file".into())
    }
}
