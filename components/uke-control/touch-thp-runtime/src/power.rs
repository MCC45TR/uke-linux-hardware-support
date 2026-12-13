// SPDX-License-Identifier: GPL-3.0-or-later
// Apply the fitted charger-noise mode only when no contacts are reported.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use super::panel::TransferError;

pub fn usb_online(path: &Path) -> Option<bool> {
    let mut bytes = [0; 3];
    let mut file = File::open(path).ok()?;
    file.read_exact(&mut bytes[..2]).ok()?;
    if file.read(&mut bytes[2..]).ok()? != 0 {
        return None;
    }
    match &bytes[..2] {
        b"0\n" => Some(false),
        b"1\n" => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, io};

    #[test]
    fn defers_for_contacts_and_retries_only_on_admitted_power_or_panel_changes() {
        let mut mode = Mode::default();
        let applied = Cell::new(0);
        let apply = |_| { applied.set(applied.get() + 1); Ok(()) };
        mode.idle_update(true, || panic!("power read during contact"), apply).unwrap();
        mode.idle_update(false, || Some(true), apply).unwrap();
        mode.changed();
        mode.idle_update(false, || Some(true), apply).unwrap();
        assert_eq!(applied.get(), 1);
        mode.changed();
        assert!(mode.idle_update(false, || Some(false), |_| Err(io::Error::other("driver rejected mode").into())).is_err());
        mode.changed();
        mode.idle_update(false, || Some(false), apply).unwrap();
        assert_eq!(applied.get(), 1);
        mode.reloaded();
        assert!(matches!(mode.idle_update(false, || Some(false), |_| Err(TransferError::Changed)), Err(TransferError::Changed)));
        mode.idle_update(false, || Some(false), apply).unwrap();
        assert_eq!(applied.get(), 2);
    }
}

pub struct Mode {
    dirty: bool,
    attempted: Option<bool>,
}

impl Default for Mode {
    fn default() -> Self {
        Self { dirty: true, attempted: None }
    }
}

impl Mode {
    pub fn changed(&mut self) {
        self.dirty = true;
    }

    pub fn reloaded(&mut self) {
        *self = Self::default();
    }

    pub fn idle_update(
        &mut self,
        active_contacts: bool,
        supplied: impl FnOnce() -> Option<bool>,
        apply: impl FnOnce(bool) -> Result<(), TransferError>,
    ) -> Result<(), TransferError> {
        if !self.dirty || active_contacts {
            return Ok(());
        }
        self.dirty = false;
        let Some(supplied) = supplied().filter(|value| self.attempted != Some(*value)) else {
            return Ok(());
        };
        self.attempted = Some(supplied);
        let result = apply(supplied);
        if matches!(result, Err(TransferError::Changed)) {
            self.reloaded();
        }
        result
    }
}
