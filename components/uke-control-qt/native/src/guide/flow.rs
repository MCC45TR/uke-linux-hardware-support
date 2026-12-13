// SPDX-License-Identifier: MIT

use super::catalog_actions;
use serde_json::{json, Value};
use std::ffi::{c_char, CStr};
use std::ptr;
use ukectl::tui::Parameters;

const MAX_DRAFT_UNITS: usize = 4096;
const MAX_EDIT: usize = 64 * 1024;
const MAX_OBSERVATION: usize = 512 * 1024;
const MAX_RELATION: usize = 128;
const SUBMIT: u32 = 0;
const RELATED: u32 = 1;
const REFRESH: u32 = 2;

#[derive(Default)]
pub struct Flow {
    action: String,
    draft: Parameters,
    observation: Option<Observation>,
}

struct Observation {
    id: String,
    values: Parameters,
    origin: String,
    stale: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Edit {
    Ignored,
    Unchanged,
    Changed,
    Invalidated,
}

fn defaults(action: &Value) -> Parameters {
    action["parameters"].as_array().into_iter().flatten().filter_map(|entry| {
        Some((entry["id"].as_str()?.to_owned(), entry["default"].as_str().unwrap_or_default().to_owned()))
    }).collect()
}

fn merge_draft(values: &mut Parameters, draft: &Parameters) {
    for (key, value) in values {
        if let Some(draft) = draft.get(key) {
            value.clone_from(draft);
        }
    }
}

fn action_named<'a>(actions: &'a [Value], id: &str) -> Result<&'a Value, &'static str> {
    actions.iter().find(|action| action["id"] == id).ok_or("Unknown action identifier")
}

impl Flow {
    pub(super) fn open(&mut self, model: &Value) -> Option<()> {
        let action = model["guide"]["id"].as_str()?.to_owned();
        let draft = serde_json::from_value(model["draft"].clone()).ok()?;
        *self = Self { action, draft, observation: None };
        Some(())
    }

    fn edit(&mut self, key: &str, value: &str) -> Edit {
        let Some(current) = self.draft.get_mut(key) else { return Edit::Ignored };
        if value.encode_utf16().count() > MAX_DRAFT_UNITS {
            return Edit::Ignored;
        }
        if current.as_str() == value {
            return Edit::Unchanged;
        }
        value.clone_into(current);
        if let Some(observation) = self.observation.as_mut().filter(|observation|
            observation.origin != "inspect" || observation.values.contains_key(key)) {
            observation.stale = true;
            return Edit::Invalidated;
        }
        Edit::Changed
    }

    fn reset(&mut self, actions: &[Value]) -> Edit {
        let Ok(action) = action_named(actions, &self.action) else { return Edit::Ignored };
        let mut summary = Edit::Ignored;
        for (key, value) in defaults(action) {
            let edit = self.edit(&key, &value);
            if (edit as u32) > (summary as u32) {
                summary = edit;
            }
        }
        summary
    }

    fn route(&self, mode: u32, relation: &str, running: bool) -> Result<Option<(String, Parameters, String)>, String> {
        let actions = catalog_actions()?;
        match mode {
            SUBMIT => Ok(Some((self.action.clone(), self.draft.clone(), "read".into()))),
            RELATED => {
                let action = action_named(actions, &self.action)?;
                let field = match relation {
                    "inspect" => "inspect_action",
                    "preview" => "preview_action",
                    _ => return Err("This related observation is unavailable.".into()),
                };
                let id = action[field].as_str().filter(|id| !id.is_empty())
                    .ok_or("This related observation is unavailable.")?;
                let mut values = defaults(action_named(actions, id)?);
                merge_draft(&mut values, &self.draft);
                Ok(Some((id.into(), values, relation.into())))
            }
            REFRESH => {
                let Some(observation) = self.observation.as_ref().filter(|_| !running) else { return Ok(None) };
                let mut values = observation.values.clone();
                merge_draft(&mut values, &self.draft);
                Ok(Some((observation.id.clone(), values, observation.origin.clone())))
            }
            _ => Err("Unknown action route".into()),
        }
    }

    fn plan(&self, mode: u32, relation: &str, running: bool) -> Result<Option<Value>, String> {
        let Some((id, values, origin)) = self.route(mode, relation, running)? else { return Ok(None) };
        let values = serde_json::to_string(&values).map_err(|error| error.to_string())?;
        let plan = crate::client::plan_document(&id, &values)?;
        let capture = plan["effect"] == "read" && plan["terminal_required"] == false;
        if mode == REFRESH && !capture {
            return Err("This observation requires reviewed terminal access.".into());
        }
        Ok(Some(json!({"capture":capture,"origin":origin,"plan":plan})))
    }

    fn observe(&mut self, document: &Value) -> Option<()> {
        let plan = &document["plan"];
        if plan["effect"] != "read" || plan["terminal_required"] != false {
            return None;
        }
        let id = plan["action_id"].as_str()?.to_owned();
        let values = serde_json::from_value(plan["parameters"].clone()).ok()?;
        let origin = document["origin"].as_str()?.to_owned();
        self.observation = Some(Observation { id, values, origin, stale: false });
        Some(())
    }

    fn observation_view(&self) -> Value {
        self.observation.as_ref().map_or_else(|| json!({}), |observation|
            json!({"id":observation.id,"values":observation.values,"origin":observation.origin,"stale":observation.stale}))
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_action_flow_new() -> *mut Flow {
    Box::into_raw(Box::new(Flow::default()))
}

/// # Safety
/// Drop the handle once after its last use.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_action_flow_drop(flow: *mut Flow) {
    if !flow.is_null() {
        drop(unsafe { Box::from_raw(flow) });
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_action_flow_clear(flow: &mut Flow) {
    *flow = Flow::default();
}

#[no_mangle]
pub extern "C" fn uke_qt_action_flow_draft(flow: &Flow) -> *mut c_char {
    serde_json::to_string(&flow.draft).map_or(ptr::null_mut(), crate::client::text)
}

#[no_mangle]
pub extern "C" fn uke_qt_action_flow_observation(flow: &Flow) -> *mut c_char {
    crate::client::text(flow.observation_view().to_string())
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_action_flow_edit(flow: &mut Flow, document: *const u8, length: usize) -> Edit {
    if document.is_null() || length > MAX_EDIT {
        return Edit::Ignored;
    }
    let Ok(document) = serde_json::from_slice::<Value>(unsafe { std::slice::from_raw_parts(document, length) }) else {
        return Edit::Ignored;
    };
    match (document["key"].as_str(), document["value"].as_str()) {
        (Some(key), Some(value)) => flow.edit(key, value),
        _ => Edit::Ignored,
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_action_flow_reset(flow: &mut Flow) -> Edit {
    catalog_actions().map_or(Edit::Ignored, |actions| flow.reset(actions))
}

/// # Safety
/// A non-null relation is NUL-terminated and error points to writable pointer storage.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_action_flow_plan(
    flow: &Flow, mode: u32, relation: *const c_char, running: bool, error: *mut *mut c_char,
) -> *mut c_char {
    let relation = if relation.is_null() { "" } else {
        unsafe { CStr::from_ptr(relation) }.to_str().unwrap_or_default()
    };
    let result = if relation.len() > MAX_RELATION {
        Err("This related observation is unavailable.".into())
    } else {
        flow.plan(mode, relation, running)
    };
    match result {
        Ok(Some(plan)) => crate::client::text(plan.to_string()),
        Ok(None) => ptr::null_mut(),
        Err(message) => {
            if !error.is_null() {
                unsafe { error.write(crate::client::text(message)) };
            }
            ptr::null_mut()
        }
    }
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_action_flow_observe(flow: &mut Flow, document: *const u8, length: usize) -> bool {
    if document.is_null() || length > MAX_OBSERVATION {
        return false;
    }
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(document, length) }).ok()
        .is_some_and(|document| flow.observe(&document).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guide::draft_guide;

    #[test]
    fn validates_drafts_and_observes_matching_read_dependencies() {
        let actions = catalog_actions().unwrap();
        let model = draft_guide(actions, &json!({"id":"charge.mode"})).unwrap();
        let mut flow = Flow::default();
        flow.open(&model).unwrap();
        assert_eq!(flow.edit("not-in-catalog", "custom"), Edit::Ignored);
        assert_eq!(flow.edit("mode", &"\u{1f4a1}".repeat(2049)), Edit::Ignored);
        assert_eq!(flow.edit("mode", "firmware"), Edit::Changed);
        let inspect = flow.plan(RELATED, "inspect", false).unwrap().unwrap();
        assert_eq!(inspect["plan"]["action_id"], "charge.status");
        flow.observe(&inspect).unwrap();
        assert_eq!(flow.edit("mode", "slow"), Edit::Changed);
        assert!(!flow.observation.as_ref().unwrap().stale);
        let preview = flow.plan(RELATED, "preview", false).unwrap().unwrap();
        assert_eq!(preview["plan"]["parameters"]["mode"], "slow");
        flow.observe(&preview).unwrap();
        assert_eq!(flow.edit("mode", "firmware"), Edit::Invalidated);
        assert!(flow.plan(REFRESH, "", true).unwrap().is_none());
        let refreshed = flow.plan(REFRESH, "", false).unwrap().unwrap();
        assert_eq!(refreshed["plan"]["parameters"]["mode"], "firmware");
        assert_eq!(flow.reset(actions), Edit::Invalidated);
        assert_eq!(flow.draft["mode"], model["draft"]["mode"].as_str().unwrap());
        assert!(flow.plan(RELATED, "submit", false).is_err());
    }
}
