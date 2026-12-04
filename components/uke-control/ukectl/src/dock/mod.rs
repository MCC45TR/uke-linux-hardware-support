// SPDX-License-Identifier: MIT

mod controller;
mod layout;
mod mutter;
mod plasma;
mod session;

#[cfg(test)]
mod tests;

pub fn run() -> u8 { session::run() }
