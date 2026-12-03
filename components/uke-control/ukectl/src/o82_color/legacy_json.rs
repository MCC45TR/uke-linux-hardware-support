// SPDX-License-Identifier: MIT
// The preset ABI hashes and retains json-c's compact representation verbatim.

use std::ffi::{CString, c_char, c_int};
use std::ptr::{NonNull, null_mut};
use std::slice;

type Result<T> = std::result::Result<T, &'static str>;

#[repr(C)]
struct Tokener {
    _opaque: [u8; 0],
}

#[repr(C)]
struct Value {
    _opaque: [u8; 0],
}

const STRICT: c_int = 1;
const SUCCESS: c_int = 0;
const OBJECT: c_int = 4;
const PLAIN: c_int = 0;

#[link(name = "json-c")]
unsafe extern "C" {
    fn json_tokener_new_ex(depth: c_int) -> *mut Tokener;
    fn json_tokener_free(tokener: *mut Tokener);
    fn json_tokener_set_flags(tokener: *mut Tokener, flags: c_int);
    fn json_tokener_parse_ex(tokener: *mut Tokener, data: *const c_char, length: c_int) -> *mut Value;
    fn json_tokener_get_error(tokener: *mut Tokener) -> c_int;
    fn json_tokener_get_parse_end(tokener: *mut Tokener) -> usize;
    fn json_object_is_type(value: *const Value, kind: c_int) -> c_int;
    fn json_object_put(value: *mut Value) -> c_int;
    fn json_object_object_get_ex(value: *const Value, key: *const c_char, output: *mut *mut Value) -> c_int;
    fn json_object_to_json_string_length(value: *mut Value, flags: c_int, length: *mut usize) -> *const c_char;
}

struct Parser(NonNull<Tokener>);

impl Drop for Parser {
    fn drop(&mut self) { unsafe { json_tokener_free(self.0.as_ptr()) }; }
}

pub(super) struct Object(NonNull<Value>);

impl Object {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        let size = c_int::try_from(bytes.len()).map_err(|_| "Invalid profile JSON length")?;
        let parser = NonNull::new(unsafe { json_tokener_new_ex(32) })
            .map(Parser).ok_or("Profile JSON allocation failed")?;
        let token = parser.0.as_ptr();
        unsafe { json_tokener_set_flags(token, STRICT) };
        let value = NonNull::new(unsafe { json_tokener_parse_ex(token, bytes.as_ptr().cast(), size) })
            .map(Self).ok_or("Invalid profile JSON")?;
        let end = unsafe { json_tokener_get_parse_end(token) };
        let tail = bytes.get(end..).ok_or("Invalid profile JSON position")?;
        if unsafe { json_tokener_get_error(token) } != SUCCESS
            || unsafe { json_object_is_type(value.0.as_ptr(), OBJECT) } == 0
            || tail.iter().any(|&byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
        {
            return Err("Invalid profile JSON");
        }
        Ok(value)
    }

    pub(super) fn compact(&self, path: &[&str]) -> Result<Vec<u8>> {
        let mut value = self.0.as_ptr();
        for key in path {
            let key = CString::new(*key).map_err(|_| "Invalid profile metadata name")?;
            let mut child = null_mut();
            if unsafe { json_object_object_get_ex(value, key.as_ptr(), &mut child) } == 0
                || child.is_null()
            {
                return Err("Missing profile metadata");
            }
            value = child;
        }
        let mut length = 0;
        let data = unsafe { json_object_to_json_string_length(value, PLAIN, &mut length) };
        if data.is_null() {
            return Err("Profile metadata serialization failed");
        }
        // The buffer belongs to the retained object and is copied before it is mutated or freed.
        Ok(unsafe { slice::from_raw_parts(data.cast(), length) }.to_vec())
    }
}

impl Drop for Object {
    fn drop(&mut self) { unsafe { json_object_put(self.0.as_ptr()) }; }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_the_json_c_digest_input_including_slashes_and_float_tokens() {
        let root = Object::parse(br#"{"panel": {"Mode": {"a":"path/sub", "z":2.500e-1, "b":1}}}"#).unwrap();
        assert_eq!(
            root.compact(&["panel", "Mode"]).unwrap(),
            br#"{"a":"path\/sub","z":2.500e-1,"b":1}"#,
        );
        assert!(root.compact(&["panel", "missing"]).is_err());
        assert!(Object::parse(b"{} []").is_err());
    }
}
