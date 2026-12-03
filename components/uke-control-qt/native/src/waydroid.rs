// SPDX-License-Identifier: MIT

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub mod system;
mod desktop;
mod runner;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    Packages,
    Initialize,
    Prepare,
    Enable,
}

#[derive(Clone)]
pub struct Snapshot {
    pub installed: bool,
    pub initialized: bool,
    pub images_complete: bool,
    pub integration: bool,
    pub service_enabled: bool,
    pub variant: String,
    pub managed: bool,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            installed: false,
            initialized: false,
            images_complete: false,
            integration: false,
            service_enabled: false,
            variant: String::new(),
            managed: true,
        }
    }
}

impl Snapshot {
    pub fn ready(&self) -> bool {
        self.installed
            && self.initialized
            && self.images_complete
            && self.integration
            && self.service_enabled
    }

    pub fn allows_variant(&self, variant: &str) -> bool {
        allows_variant(&self.variant, variant)
    }
}

pub fn valid_variant(variant: &str) -> bool {
    matches!(variant, "GAPPS" | "VANILLA")
}

fn allows_variant(existing: &str, requested: &str) -> bool {
    existing.is_empty() || existing == requested
}

pub fn complete_image(path: &Path) -> bool {
    let check = || -> std::io::Result<bool> {
        let mut image = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let metadata = image.metadata()?;
        if !metadata.is_file() || metadata.len() < 8 * 1024 * 1024 {
            return Ok(false);
        }
        let mut superblock = [0; 1024];
        image.seek(SeekFrom::Start(1024))?;
        image.read_exact(&mut superblock)?;
        let word = |offset| u32::from_le_bytes(superblock[offset..offset + 4].try_into().unwrap());
        let shift = word(0x18);
        if superblock[0x38..0x3a] != [0x53, 0xef] || shift > 6 {
            return Ok(false);
        }
        let mut blocks = u64::from(word(4));
        if word(0x60) & 0x80 != 0 {
            blocks |= u64::from(word(0x150)) << 32;
        }
        Ok(blocks != 0
            && blocks.checked_mul(1024 << shift).is_some_and(|size| size <= metadata.len()))
    };
    check().unwrap_or(false)
}

pub trait System {
    fn inspect(&mut self) -> Snapshot;
    fn kernel_ready(&mut self) -> bool;
    fn enough_space(&mut self) -> bool;
    fn report(&mut self, phase: &'static str, error: &'static str) -> Result<(), &'static str>;
    fn run(&mut self, step: Step, variant: &str, repair: bool) -> Result<bool, &'static str>;
}

pub fn install(system: &mut impl System, variant: &str) -> Result<bool, &'static str> {
    let fail = |system: &mut dyn System, reason| {
        system.report("failed", reason)?;
        Ok(false)
    };
    if !valid_variant(variant) {
        return fail(system, "invalid-variant");
    }
    let before = system.inspect();
    if !before.allows_variant(variant) {
        return fail(system, "variant-conflict");
    }
    if !system.kernel_ready() {
        return fail(system, "system-update-required");
    }
    if before.ready() {
        system.report("ready", "")?;
        return Ok(true);
    }
    if !before.managed {
        return fail(system, "custom-installation");
    }
    if !before.images_complete && !system.enough_space() {
        return fail(system, "insufficient-space");
    }
    system.report("packages", "")?;
    if !system.run(Step::Packages, variant, false)? {
        return fail(system, "packages-failed");
    }
    let current = system.inspect();
    if !current.allows_variant(variant) {
        return fail(system, "variant-conflict");
    }
    if !current.initialized || !current.images_complete {
        system.report("images", "")?;
        if !system.run(Step::Initialize, variant, current.initialized)? {
            return fail(system, "images-failed");
        }
        let current = system.inspect();
        if !current.initialized || !current.images_complete || current.variant != variant {
            return fail(system, "images-incomplete");
        }
    }
    system.report("configure", "")?;
    if !system.run(Step::Prepare, variant, false)? {
        return fail(system, "configuration-failed");
    }
    system.report("service", "")?;
    if !system.run(Step::Enable, variant, false)? {
        return fail(system, "service-failed");
    }
    if !system.inspect().ready() {
        return fail(system, "installation-incomplete");
    }
    system.report("ready", "")?;
    Ok(true)
}

#[cfg(test)]
mod tests;
