// SPDX-License-Identifier: MIT

use crate::client::text;
use crate::setting_actions::{Launch, Outcome};
use crate::task_io::exit_status;
use serde_json::{json, Value};
use std::ffi::{c_char, CString};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::process::Command;

mod inventory;

fn read(path: &Path, limit: u64) -> Vec<u8> {
    let Ok(file) = File::open(path) else { return Vec::new() };
    let mut result = Vec::new();
    if file.take(limit).read_to_end(&mut result).is_err() { return Vec::new(); }
    result
}

fn hardware_name(path: &Path) -> String {
    let value = read(path, 256);
    let value = value.split(|byte| *byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(value.trim_ascii()).into_owned()
}

fn board_memory(address_cells: &[u8], size_cells: &[u8], regions: &[u8]) -> Option<u64> {
    const TWO_CELLS: [u8; 4] = 2_u32.to_be_bytes();
    if address_cells != TWO_CELLS || size_cells != TWO_CELLS || regions.len() % 16 != 0 {
        return None;
    }
    let memory = regions.chunks_exact(16).try_fold(0_u64, |total, region| {
        let size = u64::from_be_bytes(region[8..].try_into().ok()?);
        total.checked_add(size)
    })?;
    (1..(1 << 43)).contains(&memory).then_some(memory)
}

fn board_information(tree: &Path) -> Value {
    let compatible = read(&tree.join("compatible"), 512);
    let identifier = |prefix: &[u8]| {
        let value = compatible.split(|byte| *byte == 0)
            .find_map(|part| part.strip_prefix(prefix)).unwrap_or_default();
        String::from_utf8_lossy(value).into_owned()
    };
    let name = |path: &str| hardware_name(&tree.join(path));
    let memory = board_memory(
        &read(&tree.join("#address-cells"), 5),
        &read(&tree.join("#size-cells"), 5),
        &read(&tree.join("memory/reg"), 1025),
    );
    json!({
        "model": name("model"), "codename": identifier(b"xiaomi,"), "soc": identifier(b"qcom,").to_uppercase(),
        "processor": name("cpus/model"), "ram_type": name("memory/model"), "memory_bytes": memory,
        "pen_model": name("firmware/uke-accessories/pen-model"),
        "keyboard_model": name("firmware/uke-accessories/keyboard-model"),
    })
}

fn executable(path: &Path) -> bool {
    path.is_file() && CString::new(path.as_os_str().as_bytes()).ok()
        .is_some_and(|name| unsafe { libc::access(name.as_ptr(), libc::X_OK) } == 0)
}

fn policies(root: &Path, simulation: bool) -> Value {
    let sys = root.join("sys");
    let get = |path: PathBuf| String::from_utf8_lossy(&read(&path, 64)).trim().to_owned();
    let compatible = read(&sys.join("firmware/devicetree/base/compatible"), 4096);
    let compatible = compatible.split(|byte| *byte == 0);
    let available = !simulation && executable(&root.join("usr/libexec/uke-control/hardware-policy"))
        && compatible.clone().any(|entry| entry == b"xiaomi,uke")
        && compatible.clone().any(|entry| entry == b"qcom,sm7675");
    let active = get(sys.join("module/msm/parameters/uke_dsi_dsc_sharing"));
    let saved = get(root.join("etc/uke-control/dsi-dsc-sharing"));
    let dsc_active = active == "Y";
    let dsc_available = available && matches!(active.as_str(), "N" | "Y");
    let enabled = saved == "on" || (saved != "off" && dsc_active);
    let cpu = sys.join("devices/system/cpu");
    let cpu_available = available && get(cpu.join("cpu0/online")) == "1"
        && cpu.join("cpu3/cpu_capacity").exists() && cpu.join("cpu3/online").exists();
    json!({"dscAvailable":dsc_available,"dscActive":dsc_active,"dscEnabled":enabled,
        "dscPending":dsc_available && enabled != dsc_active,"cpuAvailable":cpu_available,
        "cpuEnabled":get(root.join("etc/uke-control/cpu-sleep")) == "on"})
}

fn lirc_name(name: &str) -> bool {
    name.strip_prefix("lirc").is_some_and(|number| {
        (1..=4).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn infrared_device(root: &Path) -> Option<PathBuf> {
    let driver = root.join("sys/bus/spi/drivers/ir-spi");
    let mut found = None;
    for entry in fs::read_dir(root.join("sys/class/lirc")).ok()?.filter_map(Result::ok) {
        let name = entry.file_name();
        if !name.to_str().is_some_and(lirc_name) || !entry.path().is_dir()
            || !entry.path().join("device/device/driver").canonicalize().is_ok_and(|path| path == driver)
        {
            continue;
        }
        let path = root.join("dev").join(name);
        if !fs::symlink_metadata(&path).is_ok_and(|metadata| {
            metadata.file_type().is_char_device() && metadata.uid() == 0 && metadata.mode() & 0o002 == 0
        }) {
            continue;
        }
        if found.is_some() { return None; }
        found = Some(path);
    }
    found
}

#[no_mangle]
pub extern "C" fn uke_qt_hardware_policies(simulation: bool) -> *mut c_char {
    text(policies(Path::new("/"), simulation).to_string())
}

fn transmitter() -> Option<PathBuf> {
    executable(Path::new("/usr/bin/ir-ctl")).then(|| infrared_device(Path::new("/"))).flatten()
}

#[no_mangle]
pub extern "C" fn uke_qt_infrared_available() -> bool {
    transmitter().is_some()
}

fn infrared_command(device: &Path, code: &[u8]) -> Option<Command> {
    if code.len() != 4 || !code.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let code = std::str::from_utf8(code).ok()?;
    let mut command = Command::new("/usr/bin/ir-ctl");
    command.arg("--device").arg(device).arg("--scancode").arg(format!("nec:0x{code}"));
    Some(command)
}

/// # Safety
/// The code must point to its stated number of readable bytes.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_infrared_start(code: *const u8, size: usize) -> Launch {
    if code.is_null() || size != 4 {
        return Launch::refused();
    }
    let code = unsafe { std::slice::from_raw_parts(code, size) };
    let Some(command) = transmitter().and_then(|device| infrared_command(&device, code)) else {
        return Launch::refused();
    };
    Launch::start("uke-infrared", async move {
        if exit_status(command, Some(Duration::from_secs(5))).await.is_ok_and(|status| status.success()) {
            Outcome::Confirmed
        } else {
            Outcome::Failed
        }
    })
}

#[derive(Clone, Copy)]
enum Policy {
    Cpu,
    Dsc,
}

impl Policy {
    fn command(self, enabled: bool) -> Command {
        let mut command = Command::new("/usr/bin/pkexec");
        let kind = match self { Self::Cpu => "cpu", Self::Dsc => "dsc" };
        command.args(["/usr/libexec/uke-control/hardware-policy", kind, if enabled { "on" } else { "off" }]);
        command
    }

    fn admitted(self, status: &Value) -> bool {
        let field = match self { Self::Cpu => "cpuAvailable", Self::Dsc => "dscAvailable" };
        status[field].as_bool() == Some(true)
    }

    fn confirmed(self, status: &Value, enabled: bool) -> bool {
        let field = match self { Self::Cpu => "cpuEnabled", Self::Dsc => "dscEnabled" };
        status[field].as_bool() == Some(enabled)
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_hardware_policy_start(dsc: bool, enabled: bool) -> Launch {
    start_policy(if dsc { Policy::Dsc } else { Policy::Cpu }, enabled, false)
}

#[no_mangle]
pub extern "C" fn uke_qt_tray_sleep(enabled: bool) -> Launch {
    start_policy(Policy::Cpu, enabled, true)
}

fn start_policy(policy: Policy, enabled: bool, tray: bool) -> Launch {
    let root = Path::new("/");
    if !policy.admitted(&policies(root, false)) {
        return Launch::refused();
    }
    Launch::start("uke-hardware-policy", async move {
        let command = if tray {
            let mut command = crate::setting_actions::quick_command("cpu");
            command.arg(if enabled { "on" } else { "off" });
            command
        } else { policy.command(enabled) };
        if exit_status(command, None).await.is_ok_and(|status| status.success())
            && policy.confirmed(&policies(root, false), enabled)
        {
            Outcome::Confirmed
        } else {
            Outcome::Failed
        }
    })
}

pub(crate) fn internal_connector(name: &str) -> bool {
    name.strip_prefix("DSI-").or_else(|| name.strip_prefix("eDP-")).is_some_and(|number| {
        (1..=4).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

pub(crate) fn profile_readback(output: &str, connector: &str, srgb: &str, p3: &str) -> i32 {
    if !internal_connector(connector) { return 0; }
    static COLOR_ESCAPES: OnceLock<regex::Regex> = OnceLock::new();
    let escapes = COLOR_ESCAPES.get_or_init(|| regex::Regex::new(r"\x1b\[[0-9;]*m").expect("fixed colour escape expression"));
    let output = escapes.replace_all(output, "");
    let mut internal = false;
    let mut source = "";
    let mut profile = "";
    for line in output.lines() {
        if let Some(header) = line.strip_prefix("Output:").filter(|text| text.starts_with(char::is_whitespace)) {
            let mut values = header.split_whitespace();
            if let (Some(index), Some(name)) = (values.next(), values.next()) {
                if index.bytes().all(|byte| byte.is_ascii_digit()) { internal = name == connector; }
            }
        }
        if internal {
            let field = line.trim();
            if let Some(value) = field.strip_prefix("Color profile source:") { source = value.trim(); }
            if let Some(value) = field.strip_prefix("ICC profile:") { profile = value.trim(); }
        }
    }
    match source {
        "EDID" => 1,
        "ICC" if !p3.is_empty() && profile == p3 => 3,
        "ICC" if !srgb.is_empty() && profile == srgb => 2,
        _ => 0,
    }
}

pub(crate) fn factory_icc_valid(data: &[u8]) -> bool {
    (132..=4 * 1024 * 1024).contains(&data.len())
        && u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize == data.len()
        && &data[12..16] == b"mntr" && &data[36..40] == b"acsp"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn reads_original_board_identifiers_and_sums_only_valid_big_endian_memory_regions() {
        let root = std::env::temp_dir().join(format!("uke-qt-board-information-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("memory")).unwrap();
        let fields: &[(&str, &[u8])] = &[
            ("compatible", b"vendor,board\0xiaomi,uke\0xiaomi,second\0qcom,sm7675\0"),
            ("model", b"  POCO Pad X1  \0ignored"),
            ("memory/model", b"LPDDR5X\0"),
            ("#address-cells", &2_u32.to_be_bytes()),
            ("#size-cells", &2_u32.to_be_bytes()),
        ];
        for (path, bytes) in fields {
            fs::write(root.join(path), bytes).unwrap();
        }
        let regions = [0x8000_0000_u64, 0x4000_0000, 0x1_0000_0000, 0x8000_0000]
            .into_iter().flat_map(u64::to_be_bytes).collect::<Vec<_>>();
        fs::write(root.join("memory/reg"), &regions).unwrap();
        let board = board_information(&root);
        assert_eq!(board["model"], "POCO Pad X1");
        assert_eq!(board["codename"], "uke");
        assert_eq!(board["soc"], "SM7675");
        assert_eq!(board["ram_type"], "LPDDR5X");
        assert_eq!(board["pen_model"], "");
        assert_eq!(board["memory_bytes"], 3 * 1024_u64.pow(3));
        fs::write(root.join("memory/reg"), &regions[..31]).unwrap();
        assert!(board_information(&root)["memory_bytes"].is_null());
        let overflow = [0, u64::MAX, 0, 2].into_iter().flat_map(u64::to_be_bytes).collect::<Vec<_>>();
        let cells = 2_u32.to_be_bytes();
        assert_eq!(board_memory(&cells, &cells, &overflow), None);
        assert_eq!(board_memory(&cells, &1_u32.to_be_bytes(), &regions), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn infrared_command_retains_selected_device_and_accepts_only_four_ascii_hex_digits() {
        let command = infrared_command(Path::new("/dev/lirc0"), b"c3Af").unwrap();
        let command = command.as_std();
        assert_eq!(command.get_program(), "/usr/bin/ir-ctl");
        assert!(command.get_args().eq(["--device", "/dev/lirc0", "--scancode", "nec:0xc3Af"].map(OsStr::new)));
        for invalid in [&b"123"[..], b"12345", b"12z4", b"12\x004", b"    "] {
            assert!(infrared_command(Path::new("/dev/lirc0"), invalid).is_none());
        }
    }

    #[test]
    fn checks_each_hardware_policy_and_requires_exact_saved_readback() {
        let status = json!({"dscAvailable": true, "dscEnabled": false, "cpuAvailable": false, "cpuEnabled": true});
        assert!(Policy::Dsc.admitted(&status));
        assert!(!Policy::Cpu.admitted(&status));
        assert!(Policy::Dsc.confirmed(&status, false));
        assert!(!Policy::Dsc.confirmed(&status, true));
        assert!(Policy::Cpu.confirmed(&status, true));
        assert!(!Policy::Cpu.confirmed(&Value::Null, false));
        for (policy, kind, enabled, requested) in [(Policy::Dsc, "dsc", false, "off"), (Policy::Cpu, "cpu", true, "on")] {
            let command = policy.command(enabled);
            let command = command.as_std();
            assert_eq!(command.get_program(), "/usr/bin/pkexec");
            assert!(command.get_args().eq(["/usr/libexec/uke-control/hardware-policy", kind, requested].map(OsStr::new)));
        }
    }
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn preserves_disabled_dsc_and_requires_the_exact_board_and_cpu_exports() {
        let root = std::env::temp_dir().join(format!("uke-qt-hardware-policy-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let put = |path: &str, data: &[u8]| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        };
        let board = "sys/firmware/devicetree/base/compatible";
        put(board, b"xiaomi,uke-like\0qcom,sm7675\0");
        let helper = "usr/libexec/uke-control/hardware-policy";
        put(helper, b"");
        fs::set_permissions(root.join(helper), fs::Permissions::from_mode(0o755)).unwrap();
        put("sys/module/msm/parameters/uke_dsi_dsc_sharing", b"Y\n");
        put("etc/uke-control/dsi-dsc-sharing", b"off\n");
        put("sys/devices/system/cpu/cpu0/online", b"1\n");
        put("sys/devices/system/cpu/cpu3/cpu_capacity", b"830\n");
        put("sys/devices/system/cpu/cpu3/online", b"1\n");
        assert_eq!(policies(&root, false)["dscAvailable"], false);
        put(board, b"xiaomi,uke\0qcom,sm7675\0");
        let live = policies(&root, false);
        assert_eq!(live["dscAvailable"], true);
        assert_eq!(live["dscActive"], true);
        assert_eq!(live["dscEnabled"], false);
        assert_eq!(live["dscPending"], true);
        assert_eq!(live["cpuAvailable"], true);
        assert_eq!(policies(&root, true)["cpuAvailable"], false);
        assert_eq!(infrared_device(&root), None);
        assert!(lirc_name("lirc1234"));
        for name in ["lirc", "lirc12345", "lirc0/../lirc1", "lirc0a"] { assert!(!lirc_name(name)); }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_confirms_the_fitted_output_and_accepts_the_existing_icc_header_contract() {
        let text = "\x1b[1mOutput: 4 DSI-1\x1b[0m\n  Color profile source: ICC\n  ICC profile: /data/display/factory-p3.icc\nOutput: 5 DP-1\n  Color profile source: EDID\n";
        assert_eq!(profile_readback(text, "DSI-1", "/data/display/factory-srgb.icc", "/data/display/factory-p3.icc"), 3);
        assert_eq!(profile_readback(text, "DP-1", "", ""), 0);
        assert_eq!(profile_readback(text, "DSI-1", "", "/other.icc"), 0);
        assert_eq!(profile_readback("Output: 1 eDP-2\n Color profile source: EDID\n", "eDP-2", "", ""), 1);
        let mut bytes = vec![0u8; 132];
        bytes[..4].copy_from_slice(&132u32.to_be_bytes());
        bytes[12..16].copy_from_slice(b"mntr");
        bytes[36..40].copy_from_slice(b"acsp");
        assert!(factory_icc_valid(&bytes));
        assert!(!factory_icc_valid(&bytes[..131]));
        bytes[3] = 131;
        assert!(!factory_icc_valid(&bytes));
    }
}
