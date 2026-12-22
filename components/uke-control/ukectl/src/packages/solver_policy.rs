// SPDX-License-Identifier: MIT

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
    pub download: u64,
    pub size: u64,
}

impl<'a> Package<'a> {
    pub(super) fn parse(text: &'a str) -> Result<Vec<Self>, String> {
        if !text.is_empty() && !text.ends_with('\x1e') {
            return Err("Incomplete Fedora package metadata report".into());
        }
        text.split_terminator('\x1e').map(|line| {
            let parts: Vec<_> = line.split('\x1f').collect();
            let [name, epoch, version, release, arch, repository, from_repo, vendor, source, provides, obsoletes, download, size] = parts[..] else {
                return Err("Invalid Fedora package metadata row".into());
            };
            let from_repo = if from_repo == "<unknown>" { "" } else { from_repo };
            if ![name, version, release, arch].into_iter().all(rpm_token) || epoch.parse::<u64>().is_err()
                || !repo_id(repository) || (!from_repo.is_empty() && !repo_id(from_repo)) || vendor.len() > 512
                || !vendor.bytes().all(|byte| !byte.is_ascii_control()) || (!source.is_empty() && !rpm_token(source))
                || provides.len() > 4 << 20 || obsoletes.len() > 1 << 20
            {
                return Err("Unsafe Fedora package metadata field".into());
            }
            let download = download.parse::<u64>().map_err(|_| "Invalid package download size")?;
            let size = size.parse::<u64>().map_err(|_| "Invalid package installed size")?;
            Ok(Self { name, epoch, version, release, arch, repository, from_repo, vendor, source, provides, obsoletes, download, size })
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
        synchronize: bool) -> Result<(), String> {
        let families = [KERNEL,"senemos-uke-linux-kernel-mainline-unstable","senemos-uke-linux-kernel-mainline-dev"];
        let family = if unstable && candidates.iter().any(|p| p.name == families[2]) { families[2] } else { KERNEL };
        let core_name = format!("{family}-core");
        let installed_cores = installed.iter().filter(|package| families.iter().any(|f| package.name == format!("{f}-core"))).collect::<Vec<_>>();
        let arches: BTreeSet<_> = installed_cores.iter().map(|package| package.arch).collect();
        let available: Vec<_> = candidates.iter().copied().filter(|package| package.name == family && arches.contains(package.arch)).collect();
        let stable = newest(available.iter().copied().filter(|package| !package.prerelease()));
        let prerelease = newest(available.iter().copied().filter(|package| package.prerelease()
            && stable.is_none_or(|stable| stable.version_order(package) == Ordering::Less)));
        self.fallback = unstable && prerelease.is_none();
        let chosen = if unstable { prerelease.or(stable) } else { stable };
        if !synchronize {
            let existing = newest(installed.iter().filter(|package| families.contains(&package.name)))
                .or_else(|| newest(installed_cores.iter().copied())).ok_or("Cannot identify the installed kernel selection")?;
            if chosen.is_none_or(|chosen| existing.version_order(chosen) != Ordering::Less) {
                self.selected_kernel = Some(existing.nevra());
                self.kernel_retention_reason = Some(if chosen.is_none() { "no_admitted_candidate" } else { "installed_kernel_current_or_newer" });
                if let Some(core) = installed_cores.iter().find(|core| core.version_order(existing) == Ordering::Equal) {
                    self.selected_release = core.kernel_release()?;
                }
                return Ok(());
            }
        }
        let chosen = chosen.ok_or("Target channel has no eligible kernel")?;
        self.selected_kernel = Some(chosen.nevra());
        let exact = |name: &str| -> Result<&'a Package<'a>, String> {
            let mut matches = candidates.iter().copied().filter(|package| package.name == name && package.arch == chosen.arch
                && package.epoch == chosen.epoch && package.version == chosen.version && package.release == chosen.release);
            match (matches.next(), matches.next()) {
                (Some(package), None) => Ok(package), _ => Err(format!("Missing or ambiguous matched kernel part: {name} {}", chosen.nevra())),
            }
        };
        let core = exact(&core_name)?;
        let suffixes: &[&str] = if core.provides("uke-kernel(merged-layout-v1)", Some("1")) { &["", "-core", "-singleboot"] }
            else { &["", "-core", "-modules", "-dtbs", "-boot"] };
        for suffix in suffixes {
            let package = exact(&format!("{family}{suffix}"))?;
            self.targets.insert(package.key(), package);
            self.scope.insert(package.key());
        }
        let release = core.kernel_release()?.ok_or("Kernel core lacks an exact kernel-uname-r provide")?;
        for package in installed.iter().filter(|package| kernel(package.name) && package.name.ends_with("-core")) {
            if package.nevra() != core.nevra() && package.kernel_release()? == Some(release) {
                return Err("Candidate overwrites an installed module directory; use a distinct kernel release".into());
            }
        }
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
    repository: &str, selected: &str, dist: &str, synchronize: bool) -> Result<Plan<'a>, String> {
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
        plan.select_kernel(installed, &source, selected == "dev", synchronize)?;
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
    fn refuses_unmatched_kernel_parts_and_preserves_a_newer_installed_release() {
        let core = format!("{KERNEL}-core");
        let profile = "uke-kernel(merged-layout-v1) = 1\nkernel-uname-r = 7.3.6-41-unstable\n";
        let installed = record(&core, "7.3.6", "41.fc46", "@System", profile);
        let installed = Package::parse(&installed).unwrap();
        let available = record(KERNEL, "7.3.6", "40.fc46", "uke-linux-dev", "");
        let available = Package::parse(&available).unwrap();
        let repos = BTreeSet::from(["uke-linux-dev".into()]);
        let fixed = plan(&installed, &available, &repos, "uke-linux-dev", "dev", ".fc46", false).unwrap();
        assert_eq!(fixed.kernel_retention_reason, Some("installed_kernel_current_or_newer"));
        assert_eq!(fixed.selected_release, Some("7.3.6-41-unstable"));
        assert!(plan(&installed, &available, &repos, "uke-linux-dev", "dev", ".fc46", true).is_err());
    }
}
