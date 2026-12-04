// SPDX-License-Identifier: MIT

use std::ffi::{c_int, c_uchar, c_uint, c_void};
use std::fmt::Write as _;
use std::ptr::{self, NonNull};

fn require(valid: bool, message: &str) -> Result<(), String> {
    if valid { Ok(()) } else { Err(message.into()) }
}

#[link(name = "crypto")]
extern "C" {
    fn EVP_MD_CTX_new() -> *mut c_void;
    fn EVP_MD_CTX_free(ctx: *mut c_void);
    fn EVP_sha256() -> *const c_void;
    fn EVP_DigestInit_ex(ctx: *mut c_void, kind: *const c_void, engine: *mut c_void) -> c_int;
    fn EVP_DigestUpdate(ctx: *mut c_void, bytes: *const c_void, length: usize) -> c_int;
    fn EVP_DigestFinal_ex(ctx: *mut c_void, bytes: *mut c_uchar, length: *mut c_uint) -> c_int;
}

pub(crate) struct Hash(NonNull<c_void>);
impl Drop for Hash { fn drop(&mut self) { unsafe { EVP_MD_CTX_free(self.0.as_ptr()); } } }

impl Hash {
    pub(crate) fn new() -> Result<Self, String> {
        let value = Self(NonNull::new(unsafe { EVP_MD_CTX_new() }).ok_or("Cannot start kernel identity check")?);
        require(unsafe { EVP_DigestInit_ex(value.0.as_ptr(), EVP_sha256(), ptr::null_mut()) } == 1,
            "Cannot start kernel identity check")?;
        Ok(value)
    }

    pub(crate) fn update(&mut self, bytes: &[u8]) -> Result<(), String> {
        require(unsafe { EVP_DigestUpdate(self.0.as_ptr(), bytes.as_ptr().cast(), bytes.len()) } == 1, "Cannot identify kernel Image")
    }

    pub(crate) fn finish(self) -> Result<String, String> {
        let mut bytes = [0u8; 64]; // EVP_MAX_MD_SIZE, even if the digest selection changes.
        let mut length = 0;
        require(unsafe { EVP_DigestFinal_ex(self.0.as_ptr(), bytes.as_mut_ptr(), &mut length) } == 1 && length == 32,
            "Cannot finish kernel identity check")?;
        let mut result = String::with_capacity(64);
        for byte in &bytes[..32] { let _ = write!(&mut result, "{byte:02x}"); }
        Ok(result)
    }
}

pub(crate) fn sha256(bytes: &[u8]) -> Result<String, String> {
    let mut hash = Hash::new()?;
    hash.update(bytes)?;
    hash.finish()
}
