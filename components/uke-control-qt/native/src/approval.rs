// SPDX-License-Identifier: MIT

use serde_json::json;
use std::ffi::{c_char, CStr};
use std::ptr;
use ukectl::tui::{Effect, Language, Review};

const MAX_TOKEN: usize = 4096;

#[derive(Default)]
pub struct Approval {
    pending: Option<Pending>,
}

struct Pending {
    review: Review,
    simulation: bool,
    read_only: bool,
}

impl Pending {
    fn blocked(&self) -> bool {
        self.simulation || (self.read_only && self.review.effect() != Effect::Read)
    }

    fn thresholds(&self) -> bool {
        self.review.action_id() == "charge.thresholds"
    }

    fn admits(&self, consent: bool, token: &str) -> bool {
        consent && !self.blocked() && self.review.confirmation(Language::English) == token
    }
}

#[repr(C)]
pub struct Presentation {
    ready: bool,
    blocked: bool,
    thresholds: bool,
}

#[repr(u32)]
pub enum ResultKind {
    Refused,
    Thresholds,
    TerminalOpened,
    TerminalFailed,
}

#[repr(C)]
pub struct Outcome {
    kind: ResultKind,
    payload: *mut c_char,
}

#[no_mangle]
pub extern "C" fn uke_qt_approval_new() -> *mut Approval {
    Box::into_raw(Box::new(Approval::default()))
}

/// # Safety
/// Drop the handle once after its last use.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_approval_drop(approval: *mut Approval) {
    if !approval.is_null() {
        drop(unsafe { Box::from_raw(approval) });
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_approval_clear(approval: &mut Approval) {
    approval.pending = None;
}

/// # Safety
/// A non-null string argument points to readable, NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_approval_prepare(
    approval: &mut Approval,
    id: *const c_char,
    parameters: *const c_char,
    simulation: bool,
    read_only: bool,
) -> Presentation {
    approval.pending = (|| {
        if id.is_null() || parameters.is_null() {
            return None;
        }
        let id = unsafe { CStr::from_ptr(id) }.to_str().ok()?;
        let parameters = unsafe { CStr::from_ptr(parameters) }.to_str().ok()?;
        let review = crate::client::review_request(id, parameters).ok()?;
        Some(Pending { review, simulation, read_only })
    })();
    approval.pending.as_ref().map_or(Presentation { ready: false, blocked: true, thresholds: false },
        |pending| Presentation { ready: true, blocked: pending.blocked(), thresholds: pending.thresholds() })
}

/// # Safety
/// A non-null token points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_approval_confirm(
    approval: &mut Approval, token: *const u8, length: usize, consent: bool,
) -> Outcome {
    let refused = Outcome { kind: ResultKind::Refused, payload: ptr::null_mut() };
    if token.is_null() || length > MAX_TOKEN {
        return refused;
    }
    let Ok(token) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(token, length) }) else {
        return refused;
    };
    let Some(pending) = approval.pending.as_ref().filter(|pending| pending.admits(consent, token)) else {
        return refused;
    };
    if pending.thresholds() {
        let values = pending.review.values();
        let Some(start) = values.get("start") else { return refused };
        let Some(end) = values.get("end") else { return refused };
        // Keep the approved values available if the Settings widget cannot start the request.
        return Outcome { kind: ResultKind::Thresholds,
            payload: crate::client::text(json!({"start":start,"end":end}).to_string()) };
    }
    let pending = approval.pending.take().expect("admitted request");
    match crate::client::launch_review(&pending.review, token, consent) {
        Ok(_) => Outcome { kind: ResultKind::TerminalOpened, payload: ptr::null_mut() },
        Err(error) => Outcome { kind: ResultKind::TerminalFailed, payload: crate::client::text(error) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_simulation_read_only_consent_and_the_reviewed_token() {
        let review = crate::client::review_request("channel.set", r#"{"channel":"unstable"}"#).unwrap();
        let token = review.confirmation(Language::English).to_owned();
        let mut pending = Pending { review, simulation: true, read_only: false };
        assert!(!pending.admits(true, &token));
        pending.simulation = false;
        pending.read_only = true;
        assert!(!pending.admits(true, &token));
        pending.read_only = false;
        assert!(!pending.admits(false, &token));
        assert!(!pending.admits(true, "wrong"));
        assert!(pending.admits(true, &token));
    }

    #[test]
    fn preserves_exact_threshold_values_across_an_unsuccessful_ui_attempt() {
        let mut approval = Approval::default();
        let values = c"{\"start\":\"71\",\"end\":\"81\"}";
        let view = unsafe { uke_qt_approval_prepare(
            &mut approval, c"charge.thresholds".as_ptr(), values.as_ptr(), false, false) };
        assert!(view.ready && view.thresholds && !view.blocked);
        let token = approval.pending.as_ref().unwrap().review.confirmation(Language::English).to_owned();
        for _ in 0..2 {
            let outcome = unsafe { uke_qt_approval_confirm(&mut approval, token.as_ptr(), token.len(), true) };
            assert!(matches!(outcome.kind, ResultKind::Thresholds));
            let reply = unsafe { std::ffi::CString::from_raw(outcome.payload) };
            assert_eq!(serde_json::from_slice::<serde_json::Value>(reply.to_bytes()).unwrap(), json!({"start":"71","end":"81"}));
        }
        uke_qt_approval_clear(&mut approval);
        let outcome = unsafe { uke_qt_approval_confirm(&mut approval, token.as_ptr(), token.len(), true) };
        assert!(matches!(outcome.kind, ResultKind::Refused));
    }
}
