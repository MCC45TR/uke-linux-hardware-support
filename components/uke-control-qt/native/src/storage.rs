// SPDX-License-Identifier: MIT

use crate::client::text;
use serde_json::{json, Value};
use std::ffi::c_char;

fn children(node: &Value) -> impl Iterator<Item = &Value> + Clone {
    node["children"].as_array().into_iter().flatten()
}

fn has_mount(node: &Value, path: &str) -> bool {
    node["mountpoints"].as_array().into_iter().flatten().any(|mount| mount == path)
        || children(node).any(|child| has_mount(child, path))
}

fn valid_device(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 80 && bytes.next().is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

fn linux_partitions(inventory: &Value) -> Vec<Value> {
    let partitions = inventory.as_array().into_iter().flatten().flat_map(children)
        .filter(|entry| entry["type"] == "part");
    let root_on_userdata = partitions.clone()
        .any(|entry| entry["partlabel"] == "userdata" && has_mount(entry, "/"));
    let (mut roots, mut others) = (Vec::new(), Vec::new());
    for node in partitions {
        let name = node["name"].as_str().unwrap_or("");
        if !valid_device(name) {
            continue;
        }
        let label = node["partlabel"].as_str().unwrap_or("");
        let filesystem = node["fstype"].as_str().unwrap_or("");
        let root = has_mount(node, "/");
        let role = if root {
            "root"
        } else if has_mount(node, "/boot/efi") {
            "esp"
        } else if has_mount(node, "/boot") {
            "linux_boot"
        } else if root_on_userdata && matches!(label, "boot_a" | "boot_b") {
            label
        } else if !filesystem.is_empty()
            && matches!(label, "linux" | "linux2" | "linux_boot" | "linux_swap" | "esp")
        {
            label
        } else {
            continue;
        };
        let entry = json!({
            "role": role,
            "device": format!("/dev/{name}"),
            "filesystem": filesystem,
            "size": node["size"].as_f64().filter(|size| *size > 0.0),
            "root": root,
            "encrypted": filesystem == "crypto_LUKS",
        });
        if root {
            roots.push(entry);
        } else {
            others.push(entry);
        }
    }
    roots.append(&mut others);
    roots
}

/// # Safety
/// Non-null `data` points to `size` readable bytes for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_linux_partitions(data: *const u8, size: usize) -> *mut c_char {
    if data.is_null() {
        return std::ptr::null_mut();
    }
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(data, size) })
        .map(|inventory| text(Value::Array(linux_partitions(&inventory)).to_string()))
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_root_sorts_first_and_only_userdata_exposes_boot_slots() {
        let mut inventory = json!([{"children":[
            {"name":"sda1","type":"part","partlabel":"boot_a","size":524288},
            {"name":"sda2","type":"part","partlabel":"userdata","fstype":"crypto_LUKS","size":1099511627776_u64,
             "children":[{"mountpoints":[null],"children":[{"mountpoints":["/"]}]}]},
            {"name":"sda3","type":"part","partlabel":"elsewhere","mountpoints":["/boot/efi"]},
            {"name":"sda4","type":"part","partlabel":"linux2","fstype":"btrfs","size":0}
        ]}]);
        let result = linux_partitions(&inventory);
        assert_eq!(result.iter().map(|entry| entry["role"].as_str().unwrap()).collect::<Vec<_>>(),
            ["root", "boot_a", "esp", "linux2"]);
        assert_eq!(result[0]["device"], "/dev/sda2");
        assert_eq!(result[0]["encrypted"], true);
        assert_eq!(result[0]["size"].as_f64(), Some(1099511627776.0));
        assert_eq!(result[3]["size"], Value::Null);
        inventory[0]["children"][1]["partlabel"] = json!("linux");
        assert_eq!(linux_partitions(&inventory).len(), 3);
    }

    #[test]
    fn unknown_unformatted_and_invalid_devices_do_not_appear() {
        let inventory = json!([{"children":[
            {"name":"../sda1","type":"part","mountpoints":["/"]},
            {"name":"sda2","type":"part","partlabel":"android","fstype":"ext4"},
            {"name":"sda3","type":"part","partlabel":"linux"},
            {"name":"sda4","type":"disk","mountpoints":["/boot"]},
            {"name":"sda5","type":"part","partlabel":"linux_swap","fstype":"swap"},
            {"name":"sda6","type":"part","partlabel":"boot_b"}
        ]}]);
        let result = linux_partitions(&inventory);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["device"], "/dev/sda5");
        assert_eq!(result[0]["role"], "linux_swap");
    }
}
