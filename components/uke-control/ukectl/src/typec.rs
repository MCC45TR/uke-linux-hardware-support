// SPDX-License-Identifier: MIT

use crate::{boot, display, process, state, sysfs::Sysfs, usb_inhibit::{self, GadgetLock, Inhibit}};
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_millis(100);
const TIMEOUT: Duration = Duration::from_secs(10);
const CAPABILITY: &str = "uke-usb-gadget-ownership-api";

#[derive(Default)]
struct Graph {
    profile: bool,
    port: Option<PathBuf>,
    role: Option<PathBuf>,
    controller_matches: bool,
    partner: Option<(PathBuf, u64, u64)>,
    typec_role: String,
    controller_role: String,
    storage: bool,
    network: bool,
    display: bool,
    gadget: bool,
}

fn value(sysfs: &Sysfs, path: &Path) -> Result<String, String> {
    Ok(sysfs.attribute(path)?.unwrap_or_default())
}

fn compatible(sysfs: &Sysfs, path: &Path, ids: &[&[u8]]) -> bool {
    let Ok(Some(bytes)) = sysfs.attribute_bytes(path) else { return false };
    ids.iter().all(|id| bytes.split_inclusive(|&byte| byte == 0).any(|name| name == *id))
}

fn usb_ancestor(sysfs: &Sysfs, path: &Path) -> bool {
    sysfs.resolve(path).is_some_and(|path| path.ancestors().take_while(|parent| parent.starts_with(sysfs.root()))
        .any(|parent| sysfs.resolve(&parent.join("idVendor")).is_some()))
}

fn selected(input: &str) -> &str {
    match (input.find('['), input.find(']')) {
        (Some(start), Some(end)) if end > start => &input[start + 1..end],
        _ => input,
    }
}

fn graph(sysfs: &Sysfs) -> Result<Graph, String> {
    let root = sysfs.root();
    let dt = root.join("sys/firmware/devicetree/base");
    let class = root.join("sys/class");
    let profile = compatible(sysfs, &dt.join("compatible"), &[b"xiaomi,uke\0", b"qcom,sm7675\0"])
        && value(sysfs, &dt.join("chosen/senemos,usb-profile"))? == "typec-v1";
    let mut current = Graph { profile, ..Graph::default() };
    let mut ports = sysfs.entries(&class.join("typec"))?;
    ports.retain(|path| path.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_prefix("port"))
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())));
    if let [port] = ports.as_slice() {
        let name = port.file_name().ok_or("PORT_ASSOCIATION_AMBIGUOUS")?.to_string_lossy();
        let port = sysfs.resolve(port).ok_or("PORT_ASSOCIATION_AMBIGUOUS")?;
        let partner = port.join(format!("{name}-partner"));
        if let Some((partner, metadata)) = sysfs.resolve(&partner)
            .and_then(|partner| fs::metadata(&partner).ok().map(|metadata| (partner, metadata)))
        {
            current.partner = Some((partner, metadata.dev(), metadata.ino()));
        }
        current.typec_role = selected(&value(sysfs, &port.join("data_role"))?).into();
        current.port = Some(port);
    }
    if let [role] = sysfs.entries(&class.join("usb_role"))?.as_slice() {
        let role = sysfs.resolve(role).ok_or("PORT_ASSOCIATION_AMBIGUOUS")?;
        current.controller_matches = role.ancestors().take_while(|parent| parent.starts_with(root)).any(|parent|
            compatible(sysfs, &parent.join("of_node/compatible"), &[b"qcom,sm7675-dwc3-typec\0"]));
        current.controller_role = value(sysfs, &role.join("role"))?;
        current.role = Some(role);
    }

    current.storage = sysfs.entries(&class.join("block"))?.iter().any(|path| usb_ancestor(sysfs, path));
    for path in sysfs.entries(&class.join("net"))? {
        if !usb_ancestor(sysfs, &path.join("device")) {
            continue;
        }
        let flags = value(sysfs, &path.join("flags"))?;
        let raw = flags.strip_prefix("0x").unwrap_or(&flags);
        if !raw.bytes().all(|byte| byte.is_ascii_hexdigit()) || !u32::from_str_radix(raw, 16).is_ok_and(|flags| flags & 1 == 0) {
            current.network = true;
            break;
        }
    }
    for path in sysfs.entries(&class.join("drm"))? {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if (name.contains("-DP-") || name.contains("-HDMI-A-")) && value(sysfs, &path.join("enabled"))? == "enabled" {
            current.display = true;
            break;
        }
    }
    for path in sysfs.entries(&class.join("udc"))? {
        let function = value(sysfs, &path.join("function"))?;
        if !function.is_empty() && function != "unavailable" {
            current.gadget = true;
            break;
        }
    }
    Ok(current)
}

impl Graph {
    fn require_port(&self) -> Result<&Path, &'static str> {
        if !self.profile { return Err("FULL_TYPEC_PROFILE_REQUIRED"); }
        if !self.controller_matches { return Err("PORT_ASSOCIATION_AMBIGUOUS"); }
        self.port.as_deref().ok_or("PORT_ASSOCIATION_AMBIGUOUS")
    }

    fn same_partner(&self, other: &Self) -> bool {
        self.partner.is_some() && self.partner == other.partner && self.port == other.port && self.role == other.role
    }

    fn requests(&self, desired: &str, allow_owned_teardown: bool) -> Result<bool, &'static str> {
        if !matches!(desired, "host" | "device") { return Err("INVALID_DATA_ROLE"); }
        self.require_port()?;
        if self.partner.is_none() { return Err("NO_ATTACHED_PARTNER"); }
        if self.typec_role == desired && self.controller_role == desired { return Ok(true); }
        if self.storage { return Err("USB_STORAGE_ATTACHED"); }
        if self.network { return Err("USB_NETWORK_IN_USE"); }
        if self.display { return Err("EXTERNAL_DISPLAY_IN_USE"); }
        if self.gadget && !allow_owned_teardown { return Err("GADGET_REQUIRES_OWNED_TEARDOWN"); }
        if !matches!(self.typec_role.as_str(), "host" | "device")
            || !matches!(self.controller_role.as_str(), "host" | "device" | "none")
        {
            return Err("ROLE_STATE_UNAVAILABLE");
        }
        Ok(false)
    }

    fn stable_for_recovery(&self) -> bool {
        self.require_port().is_ok() && !self.storage && !self.network && !self.display && !self.gadget
            && matches!(self.typec_role.as_str(), "host" | "device") && self.typec_role == self.controller_role
    }
}

fn gadget_api() -> Result<(), String> {
    if !process::rpm_api(CAPABILITY, "2") { return Err("GADGET_OWNERSHIP_API2_REQUIRED".into()); }
    Ok(())
}

fn current_partner(sysfs: &Sysfs, first: &Graph) -> Result<Graph, String> {
    let current = graph(sysfs)?;
    if !first.same_partner(&current) { return Err("ATTACHMENT_CHANGED".into()); }
    Ok(current)
}

fn open_control(path: &Path) -> Result<File, String> {
    const REFUSAL: &str = "TYPEC_SYSFS_NOT_WRITABLE";
    let file = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path).map_err(|_| REFUSAL)?;
    let mut format = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // fstatfs initializes format on success.
    if unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) } != 0
        || unsafe { format.assume_init() }.f_type != libc::SYSFS_MAGIC
    {
        return Err(REFUSAL.into());
    }
    Ok(file)
}

fn write_control(file: &mut File, data: &str) -> io::Result<bool> {
    loop {
        match file.write(data.as_bytes()) {
            Ok(count) => return Ok(count == data.len()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
}

fn converge(mut read: impl FnMut() -> Result<bool, String>) -> Result<bool, String> {
    let deadline = Instant::now() + TIMEOUT;
    let mut matches = 0;
    while Instant::now() < deadline {
        matches = if read()? { matches + 1 } else { 0 };
        if matches == 3 { return Ok(true); }
        thread::sleep(INTERVAL);
    }
    Ok(false)
}

fn ascii(value: &str) -> String {
    value.bytes().map(|byte| match byte { 32..=126 if !matches!(byte, b'"' | b'\\') => char::from(byte), _ => '?' }).collect()
}

#[derive(Default)]
struct RoleReceipt {
    before_typec: String,
    before_controller: String,
    after_typec: String,
    after_controller: String,
    accepted: bool,
    observed: bool,
    noop: bool,
}

fn change_role(sysfs: &Sysfs, desired: &str, receipt: &mut RoleReceipt) -> Result<(), String> {
    let first = graph(sysfs)?;
    receipt.before_typec.clone_from(&first.typec_role);
    receipt.before_controller.clone_from(&first.controller_role);
    receipt.noop = first.requests(desired, true)?;
    if receipt.noop {
        receipt.after_typec.clone_from(&receipt.before_typec);
        receipt.after_controller.clone_from(&receipt.before_controller);
        receipt.observed = true;
        return Ok(());
    }
    gadget_api()?;
    let lock = GadgetLock::open()?;
    let mut inhibit = Inhibit::open()?;
    if current_partner(sysfs, &first)?.gadget {
        if value(sysfs, Path::new("/run/senemos-uke/usb-gadget-profile"))? != "auto-acm" {
            return Err("FOREIGN_OR_LEGACY_GADGET_BOUND".into());
        }
        inhibit.begin()?;
        lock.release()?;
        let cleanup = process::capture(Command::new("/usr/libexec/senemos-uke/uke-usb-network").arg("stop-auto"),
            TIMEOUT, 4096);
        lock.acquire()?;
        if !cleanup.is_ok_and(|(status, _)| status.success()) {
            return Err("OWNED_GADGET_TEARDOWN_FAILED".into());
        }
    }
    let current = current_partner(sysfs, &first)?;
    current.requests(desired, false)?;
    let mut control = open_control(&current.require_port()?.join("data_role"))?;
    inhibit.begin()?;
    let result = write_control(&mut control, &format!("{desired}\n"));
    match result {
        Ok(true) => receipt.accepted = true,
        Ok(false) => return Err("TYPEC_REQUEST_FAILED: short write".into()),
        Err(error) => return Err(format!("TYPEC_REQUEST_FAILED: {error}")),
    }
    receipt.observed = converge(|| {
        let current = graph(sysfs)?;
        receipt.after_typec.clone_from(&current.typec_role);
        receipt.after_controller.clone_from(&current.controller_role);
        if !first.same_partner(&current) { return Err("ATTACHMENT_CHANGED".into()); }
        Ok(current.typec_role == desired && current.controller_role == desired)
    })?;
    if !receipt.observed { return Err("ROLE_CONVERGENCE_TIMEOUT".into()); }
    inhibit.complete();
    Ok(())
}

pub fn role(desired: &str) -> Result<(u8, Value), String> {
    let _manager = state::lock(Path::new(state::DIRECTORY), false)?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    let mut receipt = RoleReceipt::default();
    let error = change_role(&sysfs, desired, &mut receipt).err();
    let status = match error.as_deref() { None => 0, Some("ROLE_CONVERGENCE_TIMEOUT") => 124, _ => 69 };
    Ok((status, json!({"schema": "org.uke.control.usb.request.v1", "requested_data_role": ascii(desired),
        "write_accepted": receipt.accepted, "observed_match": receipt.observed, "already_matching": receipt.noop,
        "before_typec": ascii(&receipt.before_typec), "before_controller": ascii(&receipt.before_controller),
        "after_typec": ascii(&receipt.after_typec), "after_controller": ascii(&receipt.after_controller),
        "error": error.as_deref().map(ascii), "physical_validation": "NOT_ESTABLISHED", "persisted": false})))
}

#[derive(Default)]
struct DisplayReceipt {
    before: String,
    after: String,
    accepted: bool,
    observed: bool,
    noop: bool,
}

fn require_mst(sysfs: &Sysfs, profile: &str) -> Result<(), String> {
    if profile == "dual-display" {
        if let Some(reason) = display::mst_refusal(sysfs)? {
            return Err(reason.into());
        }
    }
    Ok(())
}

fn change_profile(sysfs: &Sysfs, profile: &str, receipt: &mut DisplayReceipt) -> Result<(), String> {
    display::profile_pin("[C] D E F", profile)?;
    let first = graph(sysfs)?;
    first.require_port()?;
    let (partner, _, _) = first.partner.as_ref().ok_or("NO_ATTACHED_PARTNER")?;
    require_mst(sysfs, profile)?;
    let controls = display::pin_controls(sysfs)?;
    let control = match controls.as_slice() {
        [control] => control,
        [] => return Err("DP_ALTMODE_CONTROL_UNAVAILABLE".into()),
        _ => return Err("DP_ALTMODE_CONTROL_AMBIGUOUS".into()),
    };
    if control == partner || !control.starts_with(partner) { return Err("DP_PARTNER_ASSOCIATION_INVALID".into()); }
    receipt.before = value(sysfs, control)?;
    let pin = display::profile_pin(&receipt.before, profile)?;
    let observed = format!("[{pin}]");
    receipt.noop = receipt.before.contains(&observed);
    if receipt.noop {
        receipt.after.clone_from(&receipt.before);
        receipt.observed = true;
        return Ok(());
    }
    if first.storage { return Err("USB_STORAGE_ATTACHED".into()); }
    if first.network { return Err("USB_NETWORK_IN_USE".into()); }
    if first.gadget { return Err("GADGET_REQUIRES_OWNED_TEARDOWN".into()); }
    gadget_api()?;
    let _lock = GadgetLock::open()?;
    let mut inhibit = Inhibit::open()?;
    let current = current_partner(sysfs, &first)?;
    if current.storage || current.network || current.gadget { return Err("USB_RESOURCE_IN_USE".into()); }
    if value(sysfs, control)? != receipt.before { return Err("PIN_ASSIGNMENT_CHANGED".into()); }
    require_mst(sysfs, profile)?;
    let mut control_fd = open_control(control)?;
    inhibit.begin()?;
    match write_control(&mut control_fd, &format!("{pin}\n")) {
        Ok(true) => receipt.accepted = true,
        Ok(false) => return Err("PIN_REQUEST_SHORT_WRITE".into()),
        Err(error) => return Err(format!("PIN_REQUEST_FAILED: {error}")),
    }
    receipt.observed = converge(|| {
        current_partner(sysfs, &first)?;
        receipt.after = value(sysfs, control)?;
        Ok(receipt.after.contains(&observed))
    })?;
    if !receipt.observed { return Err("PIN_CONVERGENCE_TIMEOUT".into()); }
    inhibit.complete();
    Ok(())
}

pub fn profile(profile: &str) -> Result<(u8, Value), String> {
    let _manager = state::lock(Path::new(state::DIRECTORY), false)?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    let mut receipt = DisplayReceipt::default();
    let error = change_profile(&sysfs, profile, &mut receipt).err();
    let status = match error.as_deref() { None => 0, Some("PIN_CONVERGENCE_TIMEOUT") => 124, _ => 69 };
    Ok((status, json!({"schema": "org.uke.control.display.request.v1", "requested_profile": profile,
        "write_accepted": receipt.accepted, "observed_pin_match": receipt.observed, "already_matching": receipt.noop,
        "before_pin_assignments": receipt.before, "after_pin_assignments": receipt.after,
        "negotiated_dp_lanes": null, "physical_validation": "NOT_ESTABLISHED", "persisted": false, "error": error})))
}

pub fn transition_status() -> Result<Value, String> {
    let private = unsafe { libc::geteuid() } == 0;
    let state = if private { Some(usb_inhibit::status()?) } else { None };
    Ok(json!({"schema": "org.uke.control.usb.transition.v1", "private_state_readable": private, "state": state}))
}

pub fn transition_recover() -> Result<Value, String> {
    state::require_root()?;
    boot::require_board()?;
    let _manager = state::lock(Path::new(state::DIRECTORY), false)?;
    let _gadget = GadgetLock::open()?;
    if usb_inhibit::status()? == "absent" {
        return Ok(json!({"schema": "org.uke.control.usb.transition.v1", "state": "absent", "recovered": false}));
    }
    let sysfs = Sysfs::new(Path::new("/"))?;
    usb_inhibit::recover(|| {
        let first = graph(&sysfs)?;
        if !first.stable_for_recovery() { return Ok(false); }
        thread::sleep(INTERVAL);
        let current = graph(&sysfs)?;
        Ok(current.stable_for_recovery() && first.port == current.port && first.role == current.role
            && first.typec_role == current.typec_role
            && ((first.partner.is_none() && current.partner.is_none()) || first.same_partner(&current)))
    })?;
    Ok(json!({"schema": "org.uke.control.usb.transition.v1", "state": "absent", "recovered": true,
        "role_write": false, "physical_acceptance": null}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_resource_disruption_and_requires_the_same_partner_inode() {
        let mut state = Graph {
            profile: true, controller_matches: true, port: Some("/port0".into()), role: Some("/role".into()),
            partner: Some(("/port0/port0-partner".into(), 1, 2)), typec_role: "device".into(),
            controller_role: "device".into(), ..Graph::default()
        };
        assert_eq!(state.requests("on", true), Err("INVALID_DATA_ROLE"));
        state.storage = true;
        assert_eq!(state.requests("device", true), Ok(true));
        assert_eq!(state.requests("host", true), Err("USB_STORAGE_ATTACHED"));
        state.storage = false;
        state.gadget = true;
        assert_eq!(state.requests("host", true), Ok(false));
        assert_eq!(state.requests("host", false), Err("GADGET_REQUIRES_OWNED_TEARDOWN"));
        let mut detached = Graph { port: state.port.clone(), role: state.role.clone(), partner: state.partner.clone(),
            ..Graph::default() };
        assert!(state.same_partner(&detached));
        detached.partner.as_mut().unwrap().2 += 1;
        assert!(!state.same_partner(&detached));
    }

    #[test]
    fn requires_one_exact_api_two_provider_and_interrupts_convergence_on_error() {
        use crate::process::rpm_matches;
        assert!(rpm_matches("unrelated\t99\nuke-usb-gadget-ownership-api\t2\n", CAPABILITY, "2"));
        assert!(!rpm_matches("uke-usb-gadget-ownership-api\t2", CAPABILITY, "2"));
        assert!(!rpm_matches("uke-usb-gadget-ownership-api\t2\nuke-usb-gadget-ownership-api\t2\n", CAPABILITY, "2"));
        assert!(!rpm_matches("uke-usb-gadget-ownership-api\t3\n", CAPABILITY, "2"));
        let mut samples = [true, true, false, true, true, true].into_iter();
        assert_eq!(converge(|| samples.next().ok_or_else(|| "unexpected sample".into())), Ok(true));
        assert_eq!(samples.next(), None);
        assert_eq!(converge(|| Err("ATTACHMENT_CHANGED".into())).unwrap_err(), "ATTACHMENT_CHANGED");
    }
}
