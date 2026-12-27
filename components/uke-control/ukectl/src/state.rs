// SPDX-License-Identifier: MIT

#[cfg(feature = "backend")]
mod files;
#[cfg(feature = "backend")]
pub(crate) use files::*;
#[cfg(feature = "backend")]
pub(crate) use crate::strict_json::parse_strict as strict_json;

pub fn decimal(input: &str) -> Result<u64, String> {
    if input.is_empty() || !input.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Expected an unsigned integer".into());
    }
    input.parse().map_err(|_| "Expected an unsigned integer".into())
}
