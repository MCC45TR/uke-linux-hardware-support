// SPDX-License-Identifier: MIT
//! The form and its unprivileged helper use the same WirePlumber node names.
use serde_json::{json, Value};
use std::collections::HashSet;

pub fn names(csv: &str) -> Value {
    if csv == "-" {
        json!([])
    } else {
        json!(csv.split(',').collect::<Vec<_>>())
    }
}

pub fn devices(list: &Value, capture: bool) -> Option<Vec<&str>> {
    let items = list.as_array().filter(|v| v.len() <= 32)?;
    let mut seen = HashSet::new();
    items
        .iter()
        .map(|item| {
            item.as_str().filter(|s| {
                (1..=256).contains(&s.len())
                    && !s.starts_with('-')
                    && !(capture && s.ends_with(".monitor"))
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
                    && seen.insert(*s)
            })
        })
        .collect()
}
