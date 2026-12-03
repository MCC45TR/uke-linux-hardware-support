// SPDX-License-Identifier: MIT

mod bridge;
mod protocol;
mod runtime;

mod tee;

#[cfg(feature = "pogo-auth-runtime")]
mod entry;
#[cfg(feature = "pogo-auth-runtime")]
pub use entry::run_cli;
