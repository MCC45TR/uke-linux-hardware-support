// SPDX-License-Identifier: MIT

use serde_json::Value;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeveloperState {
    available: bool,
    ready_to_start: bool,
}

fn developer_state(status: &Value, stale: bool) -> DeveloperState {
    let device_role = status["role_switches"].as_array().is_some_and(|controllers| {
        matches!(controllers.as_slice(), [controller] if controller["role"] == "device")
    });
    let partner_attached = status["typec"].as_array().is_some_and(|ports| {
        ports.iter().any(|entry| entry["name"] == "port0-partner")
    });
    DeveloperState {
        available: !stale
            && status["schema"] == "org.uke.control.usb.v1"
            && status["boot_profile"] == "typec-v1",
        ready_to_start: device_role && partner_attached,
    }
}

pub(crate) fn developer_confirmed(reply: &Value, enabled: bool) -> bool {
    reply["request_converged"].as_bool() == Some(true)
        && reply["scope"] == "project_manual_acm"
        && reply["gadget_bound_observed"].as_bool() == Some(enabled)
}

/// # Safety
/// Non-null `data` points to `size` readable bytes for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_usb_developer_state(
    data: *const u8,
    size: usize,
    stale: bool,
) -> DeveloperState {
    let status = if data.is_null() {
        Value::Null
    } else {
        serde_json::from_slice(unsafe { std::slice::from_raw_parts(data, size) })
            .unwrap_or(Value::Null)
    };
    developer_state(&status, stale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_one_device_controller_and_port_zero_partner_allow_start() {
        let mut snapshot = json!({
            "schema": "org.uke.control.usb.v1", "boot_profile": "typec-v1",
            "role_switches": [{"role": "device"}],
            "typec": [{"name": "port0"}, {"name": "port0-partner"}],
        });
        assert_eq!(developer_state(&snapshot, false), DeveloperState {
            available: true, ready_to_start: true,
        });
        assert!(!developer_state(&snapshot, true).available);
        snapshot["boot_profile"] = json!("legacy");
        assert!(!developer_state(&snapshot, false).available);
        snapshot["role_switches"] = json!([{"role": "device"}, {"role": "host"}]);
        assert!(!developer_state(&snapshot, false).ready_to_start);
        snapshot["role_switches"] = json!([{"role": "device"}]);
        snapshot["typec"] = json!([{"name": "port1-partner"}]);
        assert!(!developer_state(&snapshot, false).ready_to_start);
    }

    #[test]
    fn confirmation_requires_a_boolean_for_the_requested_manual_gadget_state() {
        let mut reply = json!({
            "request_converged": true, "scope": "project_manual_acm",
            "gadget_bound_observed": false,
        });
        assert!(developer_confirmed(&reply, false));
        assert!(!developer_confirmed(&reply, true));
        reply["gadget_bound_observed"] = json!(true);
        assert!(developer_confirmed(&reply, true));
        reply["gadget_bound_observed"] = json!("true");
        assert!(!developer_confirmed(&reply, true));
        reply["gadget_bound_observed"] = json!(false);
        reply["scope"] = json!("persistent");
        assert!(!developer_confirmed(&reply, false));
    }
}
