// SPDX-License-Identifier: MIT
// Source selection rules from Uke's managed CDSP firmware helper.

use serde_json::{json, Value};
use std::io;
use std::path::Path;

type Result<T> = io::Result<T>;
type Order = [u32; 4];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Profile {
    pub(super) release: String,
    pub(super) source: String,
    pub(super) revision: u32,
}

fn number(text: &str) -> Option<u32> {
    if text.is_empty() || (text.len() > 1 && text.starts_with('0')) || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn order(release: &str) -> Option<(Order, bool)> {
    let normal = !release.ends_with("-unstable");
    let release = release.strip_suffix("-unstable").unwrap_or(release);
    let (version, revision) = release.split_once('-')?;
    let mut version = version.split('.');
    let major = number(version.next()?)?;
    let minor = number(version.next()?)?;
    let patch = number(version.next()?)?;
    let revision = number(revision)?;
    if version.next().is_some() || revision == 0 || [major, minor, patch] < [7, 3, 1] {
        return None;
    }
    let key = [major, minor, patch, revision];
    (!normal || key >= [7, 3, 5, 1]).then_some((key, normal))
}

pub(crate) fn unstable_release(release: &str) -> bool {
    order(release).is_some_and(|(_, normal)| !normal)
}

pub(crate) fn source_versioned_normal(release: &str) -> bool {
    order(release).is_some_and(|(_, normal)| normal)
}

pub(super) fn profile(
    root: &Path,
    release: &str,
    present: impl FnOnce(&Path) -> Result<bool>,
    read: impl Fn(&Path, usize) -> Result<Vec<u8>>,
) -> Result<Option<Profile>> {
    let Some((key, normal)) = order(release) else { return Ok(None); };
    let parent = root.join(release);
    let metadata_path = parent.join("source-composition.json");
    if !present(&metadata_path)? { return Ok(None); }
    let metadata = read(&metadata_path, 512 * 1024)?;
    let metadata: Value = serde_json::from_slice(&metadata).map_err(|_| io::Error::other("Invalid installed kernel source composition"))?;
    if metadata.get("cdsp_permanent_platform_instance").is_none() { return Ok(None); }
    if normal && metadata["publication"]["family"] != "senemos-uke-linux-kernel-mainline" {
        return Ok(None);
    }
    for (name, expected) in [
        ("cdsp_permanent_platform_instance", true), ("cdsp_auto_boot", false),
        ("cdsp_secure_policy_override", false), ("cdsp_start_stop_retention", true),
        ("pogo_mcu_firmware_distributed", false),
    ] {
        if metadata[name] != expected { return Err(io::Error::other("Managed CDSP/pogo hardware ownership policy differs")); }
    }
    if metadata["cdsp_context_sids"] != json!(["0x0c01", "0x0c02"]) {
        return Err(io::Error::other("Managed CDSP stream identities differ"));
    }
    let source = read(&parent.join("source-commit"), 41)?;
    let source = source.strip_suffix(b"\n").filter(|source| source.len() == 40
        && source.iter().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte)))
        .ok_or_else(|| io::Error::other("A complete protected kernel source identity is required"))?;
    let source = std::str::from_utf8(source).unwrap();
    if metadata["source_commit"] != source || metadata["kernel_release"] != release {
        return Err(io::Error::other("Installed kernel source composition does not match its release"));
    }
    Ok(Some(Profile { release: release.to_owned(), source: source.to_owned(), revision: key[3] }))
}

pub(super) fn qualified_idle_source(profile: &Profile) -> bool {
    let source = match profile.release.as_str() {
        "7.3.1-11003-unstable" => "261d85e218906f78d37810db78a4aa80cd900067",
        "7.3.1-12101-unstable" => "bba194e74ab97dcb848887fa62430c20f9d755d9",
        "7.3.1-12203-unstable" => "45d8355e366e6b75e43f441ca99b517302adf522",
        "7.3.1-12204-unstable" => "de1bdf9ab531d772a8c02847c51b01ed4ffcd42f",
        "7.3.3-28-unstable" => "8eb8316d3af498f4bbd25e89896d648d0ba37202",
        "7.3.4-2-unstable" => "385b48931882104b35cda5fddd65affa5cbdef35",
        "7.3.4-3-unstable" => "44be649381405be367cfbc47af92447545b11a1d",
        "7.3.4-4-unstable" => "4a424e96c528920d59541fa9cc2aa426a90f296e",
        "7.3.5-38" | "7.3.5-40" | "7.3.6-35-unstable" => "717f7d6c8fd26d3c066f936101b8c2011391cbf2",
        _ => return false,
    };
    profile.source == source
}

pub(super) fn targets(
    entries: impl IntoIterator<Item = Result<String>>,
    current: &str,
    module_present: impl Fn(&str) -> Result<bool>,
    verify_module: impl Fn(&str) -> Result<()>,
    load: impl Fn(&str) -> Result<Option<Profile>>,
) -> Result<Vec<Profile>> {
    let mut newest: Option<(Order, String)> = None;
    let mut current_present = false;
    for (index, release) in entries.into_iter().enumerate() {
        if index >= 128 { return Err(io::Error::other("Too many installed kernel profiles")); }
        let release = release?;
        let Some((key, normal)) = order(&release) else { continue; };
        if !module_present(&release)? { continue; }
        current_present |= release == current;
        if newest.as_ref().is_none_or(|(previous, _)| key > *previous || (key == *previous && normal)) {
            if normal && load(&release)?.is_none() { continue; }
            newest = Some((key, release));
        }
    }
    let mut selected = Vec::new();
    if current_present {
        verify_module(current)?;
        selected.extend(load(current)?);
    }
    if let Some((_, newest)) = newest.filter(|(_, release)| release != current) {
        verify_module(&newest)?;
        selected.extend(load(&newest)?);
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_full_versions_and_rejects_ambiguous_release_spellings() {
        for bad in ["7.3.1-12204", "7.3.1-012204-unstable", "7.3.1-1x-unstable", "../7.3.1-12204-unstable",
            "7.3.1--unstable", "7.2.9-1-unstable", "7.03.3-1-unstable", "7.3.3-4294967296-unstable", "7.3.3-1/2-unstable"]
        {
            assert_eq!(order(bad), None, "{bad}");
        }
        assert!(order("7.3.5-1").unwrap().0 > order("7.3.1-12204-unstable").unwrap().0);
        assert!(!order("7.3.6-35-unstable").unwrap().1);
        assert!(order("7.3.6-35").unwrap().1);
    }

    #[test]
    fn admits_only_reviewed_kernel_families_and_exact_idle_sources() {
        let root = Path::new("/fixture/profiles");
        let release = "7.3.5-38";
        let hash = "717f7d6c8fd26d3c066f936101b8c2011391cbf2";
        let mut metadata = json!({
            "source_commit": hash, "kernel_release": release, "cdsp_permanent_platform_instance": true,
            "cdsp_auto_boot": false, "cdsp_secure_policy_override": false, "cdsp_start_stop_retention": true,
            "pogo_mcu_firmware_distributed": false, "cdsp_context_sids": ["0x0c01", "0x0c02"],
            "publication": {"family": "senemos-uke-linux-kernel-mainline"},
        });
        let read = |metadata: &Value| {
            profile(root, release, |_| Ok(true), |path, _| {
                Ok(if path.ends_with("source-commit") { format!("{hash}\n").into_bytes() } else { metadata.to_string().into_bytes() })
            })
        };
        assert!(qualified_idle_source(&read(&metadata).unwrap().unwrap()));
        metadata["cdsp_auto_boot"] = Value::Bool(true);
        assert_eq!(read(&metadata).unwrap_err().to_string(), "Managed CDSP/pogo hardware ownership policy differs");
        metadata["publication"]["family"] = json!("foreign");
        assert!(read(&metadata).unwrap().is_none());
    }

    #[test]
    fn retains_running_and_newest_installed_target_preferring_the_normal_tie() {
        let current = "7.3.1-12204-unstable";
        let cohorts = ["7.3.5-40", "7.3.5-40-unstable", "7.3.5-300", current, "7.3.5-130"];
        let load = |release: &str| Ok((release != "7.3.5-130").then(|| Profile {
            release: release.to_owned(), source: String::new(), revision: order(release).unwrap().0[3],
        }));
        let selected = targets(cohorts.into_iter().map(|release| Ok(release.to_owned())), current,
            |release| Ok(release != "7.3.5-300"), |_| Ok(()), load).unwrap();
        assert_eq!(selected.iter().map(|entry| entry.release.as_str()).collect::<Vec<_>>(), [current, "7.3.5-40"]);
    }
}
