// SPDX-License-Identifier: MIT

mod policy;
mod topology;
mod fedora;
pub mod inspect;
mod physical;
mod mapper;

pub use policy::{BootRole, early_role, install_name};
pub use topology::{Layout, Phase, SlotSelection, read_topology};
pub use physical::describe;
pub use mapper::{map, prepare};
