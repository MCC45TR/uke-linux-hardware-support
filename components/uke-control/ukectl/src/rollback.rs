// SPDX-License-Identifier: MIT

use crate::kernel_update::{policy::Rollback, policy_store::rollback_report};
use crate::output;

pub enum Policy {
    Enforced,
    Permissive,
    Off,
}

pub fn command(policy: Option<Policy>, json: bool) -> Result<String, String> {
    let policy = policy.map(|policy| match policy {
        Policy::Enforced => Rollback::Enforced,
        Policy::Permissive => Rollback::Permissive,
        Policy::Off => Rollback::Off,
    });
    output::result(rollback_report(policy)?.as_bytes(), json)
}
