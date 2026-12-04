// SPDX-License-Identifier: MIT

use serde_json::{Map, Value};
use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

pub(crate) type Object = Map<String, Value>;
pub(crate) type RecordResult<T> = Result<T, &'static str>;
const LIMIT: u64 = 32768;

fn structure_limit(value: &Value) -> RecordResult<()> {
    match value {
        Value::Array(items) => {
            if items.len() > 128 { return Err("profile_structure_limit"); }
            items.iter().try_for_each(structure_limit)
        }
        Value::Object(items) => {
            if items.len() > 64 { return Err("profile_structure_limit"); }
            items.values().try_for_each(structure_limit)
        }
        _ => Ok(()),
    }
}

pub(crate) fn parse(bytes: &[u8]) -> RecordResult<Value> {
    if bytes.contains(&0) {
        return Err("profile_embedded_nul");
    }
    let document = crate::state::strict_json(bytes, 13).map_err(|error| {
        let detail = error.to_string();
        if detail.starts_with("duplicate JSON key") {
            "profile_duplicate_key"
        } else if detail.starts_with("JSON nesting exceeds bounds") {
            "profile_structure_limit"
        } else {
            "profile_json_invalid"
        }
    })?;
    structure_limit(&document)?;
    Ok(document)
}

pub(crate) fn read_with_bytes(path: &Path, trusted_uid: libc::uid_t) -> RecordResult<(Value, Vec<u8>)> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound { "qualification_record_absent" }
            else { "qualification_record_unreadable" }
        })?;
    let metadata = file.metadata().map_err(|_| "qualification_record_untrusted")?;
    if !metadata.is_file() || metadata.uid() != trusted_uid || metadata.mode() & 0o022 != 0
        || !(2..=LIMIT).contains(&metadata.len())
    {
        return Err("qualification_record_untrusted");
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|_| "qualification_record_read_failed")?;
    if bytes.len() as u64 > LIMIT {
        return Err("qualification_record_read_failed");
    }
    Ok((parse(&bytes)?, bytes))
}

pub(crate) fn object<'a>(input: &'a Value, allowed: &[&str]) -> RecordResult<&'a Object> {
    let object = input.as_object().ok_or("profile_object_required")?;
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("profile_unknown_key");
    }
    Ok(object)
}

pub(crate) fn field<'a>(input: &'a Object, key: &str) -> RecordResult<&'a Value> {
    input.get(key).ok_or("profile_field_missing")
}

pub(crate) fn identifier(value: &Value) -> RecordResult<&str> {
    let value = value.as_str().ok_or("profile_string_required")?;
    if value.is_empty() || value.len() > 128 || !value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-')
    }) {
        return Err("profile_identifier_invalid");
    }
    Ok(value)
}

pub(crate) fn digest(value: &Value) -> RecordResult<&str> {
    let value = identifier(value)?;
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
        return Err("profile_sha256_required");
    }
    Ok(value)
}

pub(crate) fn boolean(input: &Object, key: &str) -> RecordResult<bool> {
    field(input, key)?.as_bool().ok_or("profile_boolean_required")
}

pub(crate) fn integer(input: &Object, key: &str) -> RecordResult<u64> {
    field(input, key)?.as_u64().ok_or("profile_unsigned_integer_required")
}

pub(crate) fn read(path: &Path, trusted_uid: libc::uid_t) -> RecordResult<Value> {
    read_with_bytes(path, trusted_uid).map(|(document, _)| document)
}

pub(crate) const ARTIFACTS: [&str; 4] = ["firmware_sha256", "pack_identity_sha256", "dt_sha256", "module_manifest_sha256"];
pub(crate) const IDENTITIES: [&str; 5] = [
    "kernel_release", "firmware_sha256", "pack_identity_sha256", "dt_sha256", "module_manifest_sha256",
];
