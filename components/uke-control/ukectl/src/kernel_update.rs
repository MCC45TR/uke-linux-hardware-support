// SPDX-License-Identifier: MIT

pub mod boot_image;
mod boot_profile;
pub(crate) use boot_profile::valid_boot_id;
#[cfg(feature = "backend")]
mod acceptance;
#[cfg(feature = "backend")]
mod development;
#[cfg(feature = "backend")]
mod entry;
#[cfg(feature = "backend")]
pub use entry::run;
#[cfg(feature = "backend")]
pub(crate) mod boot_write;
#[cfg(feature = "backend")]
pub(crate) mod bundle;
#[cfg(feature = "backend")]
pub(crate) mod device;
#[cfg(feature = "backend")]
mod fallback;
#[cfg(feature = "backend")]
mod firmware;
#[cfg(feature = "backend")]
pub(crate) mod guard;
#[cfg(feature = "backend")]
pub(crate) mod gpt_disk;
#[cfg(feature = "backend")]
pub(crate) mod gpt_snapshot;
#[cfg(feature = "backend")]
pub(crate) mod gpt_slots;
#[cfg(feature = "backend")]
mod health;
#[cfg(feature = "backend")]
mod health_view;
#[cfg(feature = "backend")]
mod health_watch;
#[cfg(feature = "backend")]
mod in_place;
#[cfg(feature = "backend")]
mod manual;
#[cfg(feature = "backend")]
pub(crate) mod metadata;
#[cfg(feature = "backend")]
pub(crate) mod package;
#[cfg(feature = "backend")]
pub(crate) mod policy;
#[cfg(feature = "backend")]
pub(crate) mod policy_store;
#[cfg(feature = "backend")]
pub(crate) mod record;
#[cfg(feature = "backend")]
pub(crate) mod slot;
#[cfg(feature = "backend")]
mod staging;
#[cfg(feature = "backend")]
mod shared;
#[cfg(feature = "backend")]
pub(crate) mod transaction;
#[cfg(feature = "backend")]
pub(crate) mod ufs_lun;
