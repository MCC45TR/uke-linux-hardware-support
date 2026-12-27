// SPDX-License-Identifier: MIT

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

#[derive(Clone, Copy)]
struct StrictValue {
    depth: usize,
    limit: usize,
}

impl StrictValue {
    fn child(self) -> Self {
        Self { depth: self.depth + 1, ..self }
    }
}

impl<'de> DeserializeSeed<'de> for StrictValue {
    type Value = Value;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        if self.depth >= self.limit { return Err(de::Error::custom("JSON nesting exceeds bounds")); }
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for StrictValue {
    type Value = Value;

    fn expecting(&self, writer: &mut fmt::Formatter<'_>) -> fmt::Result {
        writer.write_str("a JSON value without duplicate object fields")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> { Ok(Value::Null) }
    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> { Ok(value.into()) }
    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> { Ok(value.into()) }
    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> { Ok(value.into()) }
    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        serde_json::Number::from_f64(value).map(Value::Number)
            .ok_or_else(|| E::custom("non-finite number"))
    }
    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> { Ok(value.into()) }
    fn visit_string<E: de::Error>(self, value: String) -> Result<Value, E> { Ok(value.into()) }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Value, A::Error> {
        let mut result = Vec::new();
        while let Some(item) = sequence.next_element_seed(self.child())? { result.push(item); }
        Ok(Value::Array(result))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut result = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if result.contains_key(&key) { return Err(de::Error::custom("duplicate JSON key")); }
            result.insert(key, map.next_value_seed(self.child())?);
        }
        Ok(Value::Object(result))
    }
}

pub(crate) fn parse_strict(bytes: &[u8], limit: usize) -> Result<Value, serde_json::Error> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let value = StrictValue { depth: 0, limit }.deserialize(&mut decoder)?;
    decoder.end()?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_one_complete_value() {
        let bytes = br#" {"a":[null,true,-1,2,0.5,"ok"]} "#;
        assert_eq!(parse_strict(bytes, 3).unwrap(), serde_json::json!({
            "a": [null, true, -1, 2, 0.5, "ok"]
        }));
        assert!(parse_strict(b"0 false", 65).is_err());
        assert!(parse_strict(b"null!", 65).is_err());
        assert!(parse_strict(b"1e500", 65).is_err());
    }

    #[test]
    fn rejects_repeated_keys_after_unescaping_at_every_depth() {
        for bytes in [
            br#"{"key":1,"key":2}"#.as_slice(),
            br#"[{"item":{"key":1,"\u006bey":2}}]"#,
        ] {
            assert!(parse_strict(bytes, 65).unwrap_err().to_string().contains("duplicate JSON key"));
        }
        assert!(parse_strict(br#"[{"key":1},{"key":2}]"#, 65).is_ok());
    }

    #[test]
    fn counts_the_root_and_each_child_towards_the_limit() {
        assert!(parse_strict(b"0", 0).is_err());
        assert!(parse_strict(b"0", 1).is_ok());
        for limit in [40, 65] {
            let bytes = format!("{}0{}", "[".repeat(limit - 1), "]".repeat(limit - 1));
            assert!(parse_strict(bytes.as_bytes(), limit).is_ok());
            let nested = format!("[{bytes}]");
            assert!(parse_strict(nested.as_bytes(), limit).unwrap_err()
                .to_string().contains("JSON nesting exceeds bounds"));
        }
    }
}
