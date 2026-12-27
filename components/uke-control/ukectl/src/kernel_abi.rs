// SPDX-License-Identifier: MIT
// Strip a single channel tag for comparison only. Files and RPM capabilities
// always use the complete, unmodified running or candidate release.
pub const DEV: &str = "-senemos-development";
pub const LEGACY_DEV: &str = "-unstable";
pub const STABLE: &str = "-senemos";

pub fn development(release: &str) -> Option<&str> {
    release.strip_suffix(DEV).or_else(|| release.strip_suffix(LEGACY_DEV))
}

pub fn version(release: &str) -> &str {
    development(release).or_else(|| release.strip_suffix(STABLE)).unwrap_or(release)
}

#[test]
fn senemos_channel_tags() {
    for tag in [DEV, LEGACY_DEV] {
        let id = format!("7.4.0-16{tag}");
        assert_eq!(development(&id), Some("7.4.0-16"));
        assert_eq!(version(&id), "7.4.0-16");
    }
    assert_eq!(version("7.3.9-72-senemos"), "7.3.9-72");
    assert_eq!(development("7.3.9-72-senemos"), None);
    assert_eq!(version("7.3.9-72"), "7.3.9-72");
    assert_eq!(version("7.4.0-16-senemos-development-extra"), "7.4.0-16-senemos-development-extra");
}
