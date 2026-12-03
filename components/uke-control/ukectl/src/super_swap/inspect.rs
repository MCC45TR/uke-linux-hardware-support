// SPDX-License-Identifier: MIT

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use crate::block;

use super::topology::{Layout, Phase, SlotSelection, Topology, read_topology};

pub fn image(path: impl AsRef<Path>, capacity: u64, phase: Phase, slots: SlotSelection) -> io::Result<Topology> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() != capacity {
        return Err(io::Error::other("full raw image required; compact metadata files do not contain independent slot copies"));
    }
    read_topology(&file, Layout::new(capacity, phase)?, slots)
}

pub(crate) fn open_block(path: &Path) -> io::Result<(File, libc::dev_t, u64)> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path)?;
    let metadata = file.metadata()?;
    if !metadata.file_type().is_block_device() {
        return Err(io::Error::other("opened input is not a block device"));
    }
    let identity = metadata.rdev();
    let capacity = block::capacity(&file, identity)?;
    Ok((file, identity, capacity))
}

pub fn block(path: impl AsRef<Path>) -> io::Result<Topology> {
    let (device, _, capacity) = open_block(path.as_ref())?;
    read_topology(&device, Layout::new(capacity, Phase::Ready)?, SlotSelection::All)
}
