// SPDX-License-Identifier: MIT

use crate::kernel_update::transaction::{Phase, Update};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, c_int, CString};

pub(super) const KERNEL: &str = "senemos-uke-linux-kernel-mainline";
const RETIRED: &[&str] = &["thirparty-repos-orcaslicer", "thirparty-repos-rustdesk", "thirparty-repos-solidcraft"];

const FEDORA_RETURNS: [(&str, &str, &str, &str, &str); 13] = [
    ("uke-atk", "atk", "at-spi2-core", "2.62.1", "17.fc46"),
    ("uke-atk-devel", "atk-devel", "at-spi2-core", "2.62.1", "17.fc46"),
    ("uke-at-spi2-atk", "at-spi2-atk", "at-spi2-core", "2.62.1", "17.fc46"),
    ("uke-at-spi2-atk-devel", "at-spi2-atk-devel", "at-spi2-core", "2.62.1", "17.fc46"),
    ("uke-at-spi2-core", "at-spi2-core", "at-spi2-core", "2.62.1", "17.fc46"),
    ("uke-at-spi2-core-devel", "at-spi2-core-devel", "at-spi2-core", "2.62.1", "17.fc46"),
    ("uke-gstreamer1", "gstreamer1", "gstreamer1", "1.28.8", "17.fc46"),
    ("uke-gstreamer1-devel", "gstreamer1-devel", "gstreamer1", "1.28.8", "17.fc46"),
    ("uke-libwacom", "libwacom", "libwacom", "2.20.0", "18.fc46"),
    ("uke-libwacom-data", "libwacom-data", "libwacom", "2.20.0", "18.fc46"),
    ("uke-libwacom-devel", "libwacom-devel", "libwacom", "2.20.0", "18.fc46"),
    ("uke-libwacom-utils", "libwacom-utils", "libwacom", "2.20.0", "18.fc46"),
    ("uke-libstdcxx", "libstdc++", "gcc", "16.2.1", "19.fc46"),
];
type FedoraReturn = (&'static str, &'static str, &'static str, &'static str, &'static str);

#[link(name = "rpmio")]
extern "C" { fn rpmvercmp(a: *const c_char, b: *const c_char) -> c_int; }

fn vercmp(a: &str, b: &str) -> Ordering {
    let a = CString::new(a).expect("package version token validated");
    let b = CString::new(b).expect("package version token validated");
    unsafe { rpmvercmp(a.as_ptr(), b.as_ptr()) }.cmp(&0)
}

fn rpm_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= 256 && token.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._+~^-".contains(&byte))
}

fn repo_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.:@".contains(&byte))
}

fn only_dist(value: &str, dist: &str) -> bool {
    value.rfind(".fc").is_some_and(|index| value[index..].strip_prefix(dist).is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('.')))
}

pub(super) fn kernel(name: &str) -> bool { name.starts_with("senemos-uke-linux-kernel-") }
pub(super) fn private(name: &str) -> bool { matches!(name, "uke-local-touch-data" | "uke-video-firmware-local") }

#[derive(Debug)]
pub(super) struct Package<'a> {
    pub name: &'a str,
    pub epoch: &'a str,
    pub version: &'a str,
    pub release: &'a str,
    pub arch: &'a str,
    pub repository: &'a str,
    pub from_repo: &'a str,
    pub vendor: &'a str,
    source: &'a str,
    provides: &'a str,
    obsoletes: &'a str,
    requires: &'a str,
    pub size: u64,
}

impl<'a> Package<'a> {
    pub(super) fn parse(text: &'a str) -> Result<Vec<Self>, String> {
        if !text.is_empty() && !text.ends_with('\x1e') {
            return Err("Incomplete Fedora package metadata report".into());
        }
        text.split_terminator('\x1e').map(|line| {
            let mut fields = line.split('\x1f');
            let mut parts = [""; 13];
            for field in &mut parts {
                *field = fields.next().ok_or("Invalid Fedora package metadata row")?;
            }
            // DNF reports requirements. The separate RPM header check and
            // older metadata fixtures omit this final field.
            let requires = fields.next().unwrap_or_default();
            if fields.next().is_some() {
                return Err("Invalid Fedora package metadata row".into());
            }
            let [name, epoch, version, release, arch, repository, from_repo, vendor, source, provides, obsoletes, download, size] = parts;
            let from_repo = if from_repo == "<unknown>" { "" } else { from_repo };
            if ![name, version, release, arch].into_iter().all(rpm_token) || epoch.parse::<u64>().is_err()
                || !repo_id(repository) || (!from_repo.is_empty() && !repo_id(from_repo)) || vendor.len() > 512
                || !vendor.bytes().all(|byte| !byte.is_ascii_control()) || (!source.is_empty() && !rpm_token(source))
                || requires.len() > 4 << 20 || provides.len() > 4 << 20 || obsoletes.len() > 1 << 20
            {
                return Err("Unsafe Fedora package metadata field".into());
            }
            // The solver budgets downloads from the full transaction summary.
            download.parse::<u64>().map_err(|_| "Invalid package download size")?;
            let size = size.parse::<u64>().map_err(|_| "Invalid package installed size")?;
            Ok(Self { name, epoch, version, release, arch, repository, from_repo, vendor, source, provides, obsoletes, requires, size })
        }).collect()
    }

    pub(super) fn key(&self) -> (&'a str, &'a str) { (self.name, self.arch) }

    pub(super) fn version_order(&self, other: &Self) -> Ordering {
        vercmp(self.epoch, other.epoch).then_with(|| vercmp(self.version, other.version)).then_with(|| vercmp(self.release, other.release))
    }

    pub(super) fn nevra(&self) -> String {
        if self.epoch == "0" { format!("{}-{}-{}.{}", self.name, self.version, self.release, self.arch) }
        else { format!("{}-{}:{}-{}.{}", self.name, self.epoch, self.version, self.release, self.arch) }
    }

    fn provides(&self, name: &str, version: Option<&str>) -> bool {
        self.provides.lines().any(|line| {
            let mut fields = line.split_ascii_whitespace();
            fields.next() == Some(name) && version.is_none_or(|version| {
                let relation = fields.next();
                matches!(relation, Some("=" | ">=" | "<=" | ">" | "<")) && fields.next() == Some(version) && fields.next().is_none()
            })
        })
    }

    pub(super) fn protected(&self) -> bool {
        self.provides("installonlypkg(kernel)", None) || private(self.name) || self.name.starts_with("uke-senemos-kernel-")
            || kernel(self.name) || self.name == "kernel" || (self.name.starts_with("kernel-")
                && !matches!(self.name, "kernel-headers" | "kernel-tools" | "kernel-tools-libs" | "kernel-tools-libs-devel"))
    }

    fn kernel_release(&self) -> Result<Option<&str>, String> {
        let mut release = None;
        for line in self.provides.lines() {
            let value = line.strip_prefix("kernel-uname-r = ").or_else(|| line.strip_prefix("kernel-uname-r(")?.strip_suffix(')'));
            if let Some(value) = value {
                if !rpm_token(value) || matches!(value, "." | "..") || release.is_some_and(|previous| value != previous) {
                    return Err("Invalid or ambiguous kernel release provides".into());
                }
                release = Some(value);
            }
        }
        Ok(release)
    }

    fn prerelease(&self) -> bool { ["rc", "alpha", "beta"].iter().any(|text| self.version.contains(text) || self.release.contains(text)) }
}

pub(super) type PackageKey<'a> = (&'a str, &'a str);

#[derive(Debug, Default)]
pub(super) struct Plan<'a> {
    pub targets: BTreeMap<PackageKey<'a>, &'a Package<'a>>,
    pub scope: BTreeSet<PackageKey<'a>>,
    pub retained: BTreeMap<String, &'static str>,
    pub retained_keys: BTreeSet<PackageKey<'a>>,
    pub renames: BTreeMap<String, String>,
    pub returns: BTreeSet<String>,
    pub fallback: bool,
    pub profile_change: Option<(String, String)>,
    pub selected_kernel: Option<String>,
    pub kernel_release: Option<&'a str>,
    pub selected_release: Option<&'a str>,
    pub kernel_retention_reason: Option<&'static str>,
    pub fedora_returns: bool,
    pub cxx_return: bool,
}

fn return_entry(name: &str, original: bool, cxx: bool) -> Option<&'static FedoraReturn> {
    FEDORA_RETURNS.iter().find(|entry| (if original { entry.1 } else { entry.0 }) == name && (cxx || entry.2 != "gcc"))
}

fn fedora(repo: &str) -> bool { matches!(repo, "fedora" | "updates" | "rawhide") }

pub(super) fn fedora_replacement_names() -> impl Iterator<Item = &'static str> {
    FEDORA_RETURNS.into_iter().map(|entry| entry.1).chain(["fastfetch"])
}

pub(super) fn admitted_fedora(package: &Package<'_>, cxx: bool) -> bool {
    let Some(entry) = return_entry(package.name, true, cxx) else { return true };
    fedora(package.repository) && package.vendor == "Fedora Project" && package.source == entry.2 && package.epoch == "0"
        && only_dist(package.release, ".fc46") && vercmp(package.version, entry.3) != Ordering::Less
}

fn newest<'a>(choices: impl IntoIterator<Item = &'a Package<'a>>) -> Option<&'a Package<'a>> {
    choices.into_iter().reduce(|left, right| if left.version_order(right) == Ordering::Less { right } else { left })
}

impl<'a> Plan<'a> {
    fn retain(&mut self, package: &Package<'a>, reason: &'static str) {
        self.retained_keys.insert(package.key());
        self.retained.insert(package.nevra(), reason);
    }

    fn select_kernel(&mut self, installed: &'a [Package<'a>], candidates: &[&'a Package<'a>], unstable: bool,
        synchronize: bool, state: Option<&Update>) -> Result<(), String> {
        let families = [KERNEL,"senemos-uke-linux-kernel-mainline-unstable","senemos-uke-linux-kernel-mainline-dev"];
        let family = if unstable && candidates.iter().any(|p| p.name == families[2]) { families[2] } else { KERNEL };
        let installed_cores = installed.iter().filter(|package| families.iter().any(|f| package.name == format!("{f}-core"))).collect::<Vec<_>>();
        let arches: BTreeSet<_> = installed_cores.iter().map(|package| package.arch).collect();
        let available: Vec<_> = candidates.iter().copied().filter(|package| package.name == family && arches.contains(package.arch)).collect();
        let stable = newest(available.iter().copied().filter(|package| !package.prerelease()));
        let prerelease = newest(available.iter().copied().filter(|package| package.prerelease()
            && stable.is_none_or(|stable| stable.version_order(package) == Ordering::Less)));
        self.fallback = unstable && prerelease.is_none();
        let chosen = if unstable { prerelease.or(stable) } else { stable };
        let existing = newest(installed.iter().filter(|package| families.contains(&package.name)))
            .or_else(|| newest(installed_cores.iter().copied())).ok_or("Cannot identify the installed kernel selection")?;
        let current = installed_cores.iter().find(|core| core.version_order(existing) == Ordering::Equal)
            .map(|core| core.kernel_release()).transpose()?.flatten();
        let retain = |plan: &mut Self, reason: &'static str| {
            plan.selected_kernel = Some(existing.nevra());
            plan.kernel_retention_reason = Some(reason);
            plan.selected_release = current;
        };
        let defer = |plan: &mut Self, reason: &'static str| {
            if synchronize { return Err(format!("Cannot synchronize kernel ({reason}). Inspect uke-control update status and the selected repository")); }
            retain(plan, reason);
            Ok(())
        };
        if state.is_some_and(|saved| saved.phase != Phase::Stable) {
            return defer(self, "pending_kernel_trial");
        }
        let failed = state.and_then(|saved| saved.failed.as_deref());
        if !synchronize && chosen.is_none_or(|chosen| existing.version_order(chosen) != Ordering::Less) {
            if failed.is_some() && failed == current {
                retain(self, "previously_failed_kernel");
                self.selected_release = None;
            } else {
                retain(self, if chosen.is_none() { "no_admitted_candidate" } else { "installed_kernel_current_or_newer" });
            }
            return Ok(());
        }
        let chosen = chosen.ok_or("Target channel has no eligible kernel")?;
        // Assemble the whole set before admitting even one of its RPMs. A
        // partially published mirror must not leak a kernel into upgrade '*'.
        let exact = |suffix: &str, arch: &str| -> Result<Option<&'a Package<'a>>, String> {
            let name = format!("{family}{suffix}");
            let mut matches = candidates.iter().copied().filter(|package| package.name == name && package.arch == arch
                && package.epoch == chosen.epoch && package.version == chosen.version && package.release == chosen.release);
            let part = matches.next();
            if matches.next().is_some() { return Err(format!("Ambiguous matched kernel part: {name} {}", chosen.nevra())); }
            Ok(part)
        };
        let Some(core) = exact("-core", chosen.arch)? else { return defer(self, "incomplete_kernel_set") };
        let release = core.kernel_release()?.ok_or("Kernel core lacks an exact kernel-uname-r provide")?;
        if failed == Some(release) { return defer(self, "previously_failed_kernel"); }
        let merged = core.provides("uke-kernel(merged-layout-v1)", Some("1"));
        let suffixes: &[&str] = if merged { &["", "-core", "-singleboot"] } else { &["", "-core", "-modules", "-dtbs", "-boot"] };
        let mut parts = Vec::new();
        for suffix in suffixes {
            let Some(package) = exact(suffix, chosen.arch)? else { return defer(self, "incomplete_kernel_set") };
            parts.push(package);
        }
        // Newer cores require an install-only noarch companion. Older sets
        // predate that dependency and must not acquire unrelated packages.
        let companion = format!("{family}-deploy-control");
        if core.requires.lines().any(|line| line.split_ascii_whitespace().next() == Some(&companion)) {
            let Some(control) = exact("-deploy-control", "noarch")? else { return defer(self, "incomplete_kernel_set") };
            if !control.provides("installonlypkg(kernel)", None) {
                return Err("Kernel deployment companion lacks install-only protection".into());
            }
            parts.push(control);
        }
        for package in installed.iter().filter(|package| kernel(package.name) && package.name.ends_with("-core")) {
            if package.nevra() != core.nevra() && package.kernel_release()? == Some(release) {
                return Err("Candidate overwrites an installed module directory; use a distinct kernel release".into());
            }
        }
        if merged {
            let profile = parts.iter().find(|p| p.name.ends_with("-singleboot")).ok_or("Missing boot profile")?;
            let mut profiles = installed.iter().filter(|p| p.arch == profile.arch
                && families.iter().any(|family| p.name == format!("{family}-singleboot")));
            if let Some(old) = profiles.next() {
                if profiles.next().is_some() { return Err("Multiple installed kernel boot profiles require inspection".into()); }
                if old.nevra() != profile.nevra() {
                    let migration = old.name == "senemos-uke-linux-kernel-mainline-unstable-singleboot"
                        && family == families[2] && profile.provides(old.name, None)
                        && profile.obsoletes.lines().any(|line| line.split_ascii_whitespace().next() == Some(old.name));
                    if (old.name != profile.name && !migration) || old.provides("installonlypkg(kernel)", None)
                        || profile.provides("installonlypkg(kernel)", None) || profile.version_order(old) != Ordering::Greater {
                        return defer(self, "protected_boot_profile");
                    }
                    self.profile_change = Some((old.nevra(), profile.nevra()));
                }
            }
        }
        for package in parts {
            self.targets.insert(package.key(), package);
            self.scope.insert(package.key());
        }
        self.selected_kernel = Some(chosen.nevra());
        self.kernel_release = Some(release);
        self.selected_release = Some(release);
        Ok(())
    }

    pub(super) fn exclude(&self, package: &Package<'a>, selected: &str) -> bool {
        let target = self.targets.get(&package.key());
        self.retained_keys.contains(&package.key()) || private(package.name)
            || (self.fedora_returns && (return_entry(package.name, false, self.cxx_return).is_some() || !admitted_fedora(package, self.cxx_return)))
            || (kernel(package.name) && target.is_none_or(|target| target.nevra() != package.nevra() || target.repository != package.repository))
            || (self.scope.contains(&package.key()) && package.repository != target.map_or(selected, |target| target.repository))
    }
}

pub(super) fn plan<'a>(installed: &'a [Package<'a>], available: &'a [Package<'a>], managed_ids: &BTreeSet<String>,
    repository: &str, selected: &str, dist: &str, synchronize: bool, state: Option<&Update>) -> Result<Plan<'a>, String> {
    let source: Vec<_> = available.iter().filter(|package| package.repository == repository).collect();
    let mut plan = Plan::default();
    if selected == "dev" {
        let meta = source.iter().filter(|item| item.name == "uke-core-meta");
        plan.fedora_returns = meta.clone().any(|item| item.provides("uke-core-meta(fedora-returns-v1)", Some("1")));
        plan.cxx_return = plan.fedora_returns && meta.clone().any(|item| item.provides("uke-core-meta(fedora-cxx-runtime-v1)", Some("1")));
    }
    let mut candidates: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut replacements: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for package in &source {
        if plan.fedora_returns && [false, true].into_iter().any(|original| return_entry(package.name, original, plan.cxx_return).is_some()) { continue; }
        if !only_dist(package.release, dist) { return Err(format!("Foreign-release candidate: {}", package.nevra())); }
        candidates.entry(package.key()).or_default().push(*package);
        if package.protected() { continue; }
        for name in package.obsoletes.lines().filter_map(|line| line.split_ascii_whitespace().next()) {
            if name != package.name && (package.provides(name, None) || (package.name == "thirparty-repos" && RETIRED.contains(&name))) {
                replacements.entry(name).or_default().push(*package);
            }
        }
    }
    let mut considered = BTreeSet::new();
    let mut missing = BTreeSet::new();
    for old in installed.iter().filter(|package| !package.protected()) {
        let key = old.key();
        if let Some(entry) = return_entry(old.name, false, plan.cxx_return).filter(|_| plan.fedora_returns) {
            if old.epoch != "0" || old.version != entry.3 || !only_dist(old.release, ".fc46")
                || vercmp(old.release, entry.4) == Ordering::Greater || !considered.insert(key)
            { return Err(format!("Unreviewed installed fork: {}", old.nevra())); }
            let target = newest(available.iter().filter(|package| package.name == entry.1 && package.arch == old.arch
                && admitted_fedora(package, plan.cxx_return))).ok_or_else(|| format!("An admitted original Fedora replacement is unavailable for {}", old.nevra()))?;
            plan.scope.extend([key, target.key()]);
            plan.targets.insert(target.key(), target);
            plan.returns.insert(old.nevra());
            plan.renames.insert(old.nevra(), target.nevra());
            continue;
        }
        if old.name == "fastfetch" {
            let target = newest(available.iter().filter(|package| package.key() == key && fedora(package.repository)))
                .ok_or("Original Fedora Fastfetch is unavailable; keep the installed package until its signed replacement is available")?;
            if !synchronize && target.version_order(old) == Ordering::Less { plan.retain(old, "newer_installed"); }
            else { plan.scope.insert(key); plan.targets.insert(key, target); }
            continue;
        }
        let renamed: Vec<_> = replacements.get(old.name).into_iter().flatten().copied().filter(|item|
            (item.arch == old.arch || item.arch == "noarch") && (item.name != "thirparty-repos" || !RETIRED.contains(&old.name)
                || vercmp(old.version, item.version) == Ordering::Less)).collect();
        let ours = managed_ids.contains(old.from_repo) || super::managed_repository_id(old.from_repo)
            || old.name.starts_with("uke-") || old.name.starts_with("senemos-uke-");
        if !ours && !candidates.contains_key(&key) && renamed.is_empty() { continue; }
        if !considered.insert(key) { return Err(format!("Duplicate installed package requires repair: {}.{}", key.0, key.1)); }
        plan.scope.insert(key);
        let Some(target) = newest(if renamed.is_empty() { candidates.get(&key).map(Vec::as_slice).unwrap_or_default() } else { &renamed }.iter().copied()) else {
            if synchronize { missing.insert(format!("{}.{}", key.0, key.1)); }
            else { plan.retain(old, "not_available_in_channel"); }
            continue;
        };
        if renamed.iter().any(|item| item.name != target.name) { return Err(format!("Ambiguous renamed replacement for {}.{}", key.0, key.1)); }
        if !synchronize && target.version_order(old) == Ordering::Less { plan.retain(old, "newer_installed"); continue; }
        if !renamed.is_empty() { plan.renames.insert(old.nevra(), target.nevra()); }
        if old.name == "uke-control" && !target.provides("uke-control(channel-api)", Some("1")) {
            return Err("Target uke-control lacks channel API 1; promote a compatible manager first so the return path remains available".into());
        }
        plan.scope.insert(target.key());
        plan.targets.insert(target.key(), target);
    }
    if !missing.is_empty() { return Err(format!("Target channel {selected} is incomplete. Missing replacements:\n{}", missing.into_iter().collect::<Vec<_>>().join("\n"))); }
    if installed.iter().any(|package| [KERNEL, "senemos-uke-linux-kernel-mainline-unstable", "senemos-uke-linux-kernel-mainline-dev"].iter().any(|f| package.name == *f || package.name == format!("{f}-core"))) {
        plan.select_kernel(installed, &source, selected == "dev", synchronize, state)?;
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, version: &str, release: &str, repo: &str, provides: &str) -> String {
        [name, "0", version, release, "aarch64", repo, "<unknown>", "Fedora Copr - user mcc45tr", name, provides, "", "1", "1"]
            .join("\x1f") + "\x1e"
    }

    #[test]
    fn checks_both_row_formats_and_requires_complete_sizes() {
        let header = record("sample", "2.0", "1.fc46", "@System", "");
        let dnf = header.replace('\x1e', "\x1fdep >= 1\n\x1e");
        let data = format!("{header}{dnf}");
        let rows = Package::parse(&data).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].requires, "");
        assert_eq!(rows[1].requires, "dep >= 1\n");
        assert_eq!(rows[1].size, 1);
        for bad in [
            dnf.replace('\x1e', "\x1f\x1e"),
            header.replace("\x1f1\x1e", "\x1e"),
            header.replace('\x1e', ""),
            header.replace("\x1f1\x1f1\x1e", "\x1f18446744073709551616\x1f1\x1e"),
            header.replace("\x1f1\x1e", "\x1f-\x1e"),
        ] {
            assert!(Package::parse(&bad).is_err());
        }
    }

    #[test]
    fn refuses_unmatched_kernel_parts_and_preserves_a_newer_installed_release() {
        let core = format!("{KERNEL}-core");
        let profile = "uke-kernel(merged-layout-v1) = 1\nkernel-uname-r = 7.3.6-41-unstable\n";
        let installed = record(&core, "7.3.6", "41.fc46", "@System", profile);
        let installed = Package::parse(&installed).unwrap();
        let available = record(KERNEL, "7.3.6", "40.fc46", "uke-linux-dev", "");
        let available = Package::parse(&available).unwrap();
        let repos = BTreeSet::from(["uke-linux-dev".into()]);
        let fixed = plan(&installed, &available, &repos, "uke-linux-dev", "dev", ".fc46", false, None).unwrap();
        assert_eq!(fixed.kernel_retention_reason, Some("installed_kernel_current_or_newer"));
        assert_eq!(fixed.selected_release, Some("7.3.6-41-unstable"));
        assert!(plan(&installed, &available, &repos, "uke-linux-dev", "dev", ".fc46", true, None).is_err());
    }

    const DEV: &str = "senemos-uke-linux-kernel-mainline-dev";

    fn cohort(number: u32, repo: &str, companion: bool) -> String {
        let release = format!("{number}.fc46");
        let mut data = String::new();
        for part in ["", "-core", "-singleboot", "-deploy-control"] {
            if !companion && part == "-deploy-control" { continue; }
            let name = format!("{DEV}{part}");
            let provides = match part {
                "-core" => format!("installonlypkg(kernel)\nuke-kernel(merged-layout-v1) = 1\nkernel-uname-r(7.3.9-{number}-unstable)\n"),
                "-singleboot" => String::new(),
                _ => "installonlypkg(kernel)\n".into(),
            };
            let mut row = record(&name, "7.3.9", &release, repo, &provides);
            if part == "-deploy-control" { row = row.replace("aarch64", "noarch"); }
            if part == "-core" {
                row.pop();
                row.push_str(&format!("\x1f{DEV}-deploy-control = 7.3.9-{release}\n\x1e"));
            }
            data.push_str(&row);
        }
        data
    }

    #[test]
    fn matches_noarch_companion_and_only_replaces_the_selected_profile() {
        let old = cohort(9, "@System", true);
        let installed = Package::parse(&old).unwrap();
        let next = cohort(44, "dev", true);
        let available = Package::parse(&next).unwrap();
        let proposal = plan(&installed, &available, &BTreeSet::new(), "dev", "dev", ".fc46", false, None).unwrap();
        assert_eq!(proposal.kernel_release, Some("7.3.9-44-unstable"));
        assert_eq!(proposal.targets.len(), 4);
        assert!(proposal.targets.contains_key(&(format!("{DEV}-deploy-control").as_str(), "noarch")));
        let (old, new) = proposal.profile_change.as_ref().unwrap();
        assert_eq!(*old, format!("{DEV}-singleboot-7.3.9-9.fc46.aarch64"));
        assert_eq!(*new, format!("{DEV}-singleboot-7.3.9-44.fc46.aarch64"));
        assert!(available.iter().all(|rpm| !proposal.exclude(rpm, "dev")));
    }

    #[test]
    fn incomplete_kernel_does_not_block_ordinary_package_updates() {
        let old = cohort(9, "@System", true) + &record("uke-demo", "1", "1.fc46", "@System", "");
        let installed = Package::parse(&old).unwrap();
        let next = cohort(44, "dev", false) + &cohort(43, "dev", true) + &record("uke-demo", "2", "1.fc46", "dev", "");
        let available = Package::parse(&next).unwrap();
        let proposal = plan(&installed, &available, &BTreeSet::new(), "dev", "dev", ".fc46", false, None).unwrap();
        assert_eq!(proposal.kernel_retention_reason, Some("incomplete_kernel_set"));
        assert_eq!(proposal.targets.len(), 1);
        assert!(proposal.targets.contains_key(&("uke-demo", "aarch64")));
        assert!(proposal.kernel_release.is_none());
        assert!(available.iter().filter(|rpm| kernel(rpm.name)).all(|rpm| proposal.exclude(rpm, "dev")));
        assert!(plan(&installed, &available, &BTreeSet::new(), "dev", "dev", ".fc46", true, None).is_err());
    }

    #[test]
    fn failed_or_pending_trial_is_never_reselected_by_update() {
        use crate::{install_profile::Profile, kernel_update::transaction::{Phase, Slot, Update}};
        let mut state = Update { profile: Profile::Userdata, phase: Phase::Stable, good: Slot::A,
            good_release: "7.3.9-9-unstable".into(), failed: Some("7.3.9-42-unstable".into()), candidate: None };
        let old = cohort(9, "@System", true);
        let installed = Package::parse(&old).unwrap();
        let next = cohort(42, "dev", true);
        let available = Package::parse(&next).unwrap();
        let check = |state: &Update| {
            let proposal = plan(&installed, &available, &BTreeSet::new(), "dev", "dev", ".fc46", false, Some(state)).unwrap();
            assert!(proposal.targets.is_empty() && proposal.kernel_release.is_none());
            proposal.kernel_retention_reason
        };
        assert_eq!(check(&state), Some("previously_failed_kernel"));
        assert!(plan(&installed, &available, &BTreeSet::new(), "dev", "dev", ".fc46", true, Some(&state)).is_err());
        state.phase = Phase::Trial;
        state.candidate = Some("7.3.9-41-unstable".into());
        assert_eq!(check(&state), Some("pending_kernel_trial"));
    }
}
