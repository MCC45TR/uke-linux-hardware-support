// SPDX-License-Identifier: MIT

use std::path::Path;

pub(super) const RECOVERY_MAC: &str = "02:77:00:00:00:12";
pub(super) const HOST_MAC: &str = "02:77:00:00:00:01";
pub(super) const NETWORK_MAC: &str = "02:77:00:00:00:02";
pub(super) const RECOVERY_UUID: &str = "7d64cb22-8747-4a84-b41d-96f00052ca76";
pub(super) const RECOVERY_POLICY: &str = "/etc/senemos/usb-recovery";
pub(super) const RECOVERY_ZONE: &str = "uke-recovery";
pub(super) const FIREWALL_RULE: &str =
    r#"rule family="ipv4" source address="10.77.0.1/32" destination address="10.77.0.2/32" service name="ssh" accept"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Profile {
    AutoAcm,
    ManualAcm,
    Network,
    NetworkNcm,
    RecoveryEcm,
    Pen,
    Webcam,
}

impl Profile {
    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "auto-acm" => Some(Self::AutoAcm),
            "manual-acm" => Some(Self::ManualAcm),
            "network" => Some(Self::Network),
            "network-ncm" => Some(Self::NetworkNcm),
            "recovery-ecm" => Some(Self::RecoveryEcm),
            "pen" => Some(Self::Pen),
            "webcam" => Some(Self::Webcam),
            _ => None,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::AutoAcm => "auto-acm",
            Self::ManualAcm => "manual-acm",
            Self::Network => "network",
            Self::NetworkNcm => "network-ncm",
            Self::RecoveryEcm => "recovery-ecm",
            Self::Pen => "pen",
            Self::Webcam => "webcam",
        }
    }

    pub(super) fn allows(self, name: &str) -> bool {
        match name {
            "acm.gs0" => matches!(self, Self::AutoAcm | Self::ManualAcm | Self::Network | Self::NetworkNcm),
            super::pen::FUNCTION => self == Self::Pen,
            crate::uvc_webcam::FUNCTION => self == Self::Webcam,
            "ecm.usb0" => matches!(self, Self::Network | Self::RecoveryEcm),
            "ncm.usb0" => self == Self::NetworkNcm,
            _ => false,
        }
    }
}

pub(super) fn state_line(data: &str) -> &str {
    data.trim_end_matches('\n')
}

pub(super) fn name(path: &Path) -> Option<&str> {
    path.file_name().and_then(|name| name.to_str())
}

pub(super) fn iface(input: &str) -> bool {
    !input.is_empty() && input.len() <= 15 && !matches!(input, "." | "..")
        && input.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

pub(super) fn port(input: &str) -> bool {
    input.strip_prefix("port").is_some_and(|number| {
        (1..=2).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

pub(super) fn attached_device(role: &str) -> bool {
    role == "device" || role.contains("[device]")
}

pub(super) fn network_profile(output: &str) -> bool {
    state_line(output) == format!("{RECOVERY_ZONE}\nyes\n{RECOVERY_MAC}\nmanual\n10.77.0.2/30\nyes\n\ndisabled")
}

pub(super) fn firewall_view(profile: &str, excluded: &str) -> Vec<String> {
    let mut view = Vec::new();
    let mut hidden = false;
    for line in profile.trim_end_matches('\n').split('\n') {
        let mut line = line.to_owned();
        if line.as_bytes().first().is_some_and(|byte| !byte.is_ascii_whitespace()) {
            hidden = line.split_ascii_whitespace().next() == Some(excluded);
            if let Some(prefix) = line.strip_suffix(" (active)").or_else(|| line.strip_suffix(" (disabled)")) {
                line.truncate(prefix.len());
            }
            if line.ends_with(", active)") {
                line.truncate(line.len() - ", active)".len());
                line.push(')');
            }
        }
        if !hidden && !line.starts_with("  interfaces:") {
            view.push(line);
        }
    }
    while view.last().is_some_and(String::is_empty) {
        view.pop();
    }
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firewall_normalization_retains_policy_drift_and_ignores_only_runtime_annotations() {
        let live = "public (active)\n  interfaces: wlan0\n  services: ssh\nuke-recovery (active)\n  services: ssh\ncustom (default, active)\n  sources: stable\n";
        let saved = "public\n  interfaces:\n  services: ssh\ncustom (default)\n  sources: stable\n";
        assert_eq!(firewall_view(live, RECOVERY_ZONE), firewall_view(saved, RECOVERY_ZONE));
        assert_ne!(firewall_view(live, RECOVERY_ZONE), firewall_view(&saved.replace("services: ssh", "services: http"), RECOVERY_ZONE));
        assert_ne!(firewall_view(live, ""), firewall_view(saved, ""));
    }

    #[test]
    fn only_owned_function_names_and_exact_device_role_can_be_used() {
        assert!(Profile::Network.allows("acm.gs0") && Profile::Network.allows("ecm.usb0"));
        assert!(Profile::NetworkNcm.allows("acm.gs0") && Profile::NetworkNcm.allows("ncm.usb0"));
        assert!(!Profile::NetworkNcm.allows("ecm.usb0") && !Profile::Network.allows("ncm.usb0"));
        assert!(!Profile::RecoveryEcm.allows("ncm.usb0"));
        assert_eq!(Profile::parse(Profile::NetworkNcm.name()), Some(Profile::NetworkNcm));
        assert!(!Profile::AutoAcm.allows("ecm.usb0") && !Profile::RecoveryEcm.allows("acm.gs0"));
        assert!(Profile::parse("other-ecm").is_none());
        assert!(!Profile::ManualAcm.allows("hid.usb0"));
        assert_eq!(Profile::parse(Profile::Webcam.name()), Some(Profile::Webcam));
        assert!(Profile::Webcam.allows(crate::uvc_webcam::FUNCTION));
        assert!(!Profile::Webcam.allows("acm.gs0"));
        assert!(port("port7") && port("port29") && !port("port9-partner"));
        for invalid in ["../usb0", "usb:f", "xxxxxxxxxxxxxxxx", "..", ""] {
            assert!(!iface(invalid));
        }
        assert!(iface("usb0") && iface("enp2s0.7"));
        assert!(attached_device("host [device]") && !attached_device("[host] device"));
        assert!(network_profile(&format!("uke-recovery\nyes\n{RECOVERY_MAC}\nmanual\n10.77.0.2/30\nyes\n\ndisabled\n")));
        assert!(!network_profile(&format!("uke-recovery\nyes\n{RECOVERY_MAC}\nmanual\n10.77.0.2/30\nno\n\ndisabled\n")));
    }
}
