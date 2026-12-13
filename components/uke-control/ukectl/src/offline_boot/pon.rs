// SPDX-License-Identifier: MIT
//! Read the fitted PMK8550 power-on log through the existing NVMEM ABI.
//! Format and event IDs: MiCode uke-v-oss 5712080a, drivers/soc/qcom/pmic-pon-log.c.
use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::Path;

const START: usize = 0x4b;
const BANK: usize = 0xc0 - START;
const CAPACITY: usize = 2 * BANK;
const TAIL: usize = 10 * 4;

fn cold_usb(events: &[u8; TAIL]) -> bool {
    // Only the newest complete cold start after PS_HOLD shutdown. Never
    // scan past a reset, failed boot, key press or a partial newest record.
    matches!(events, [
        4, 6, 0, 0x84, 4, 7, 0, 4,                   // PS_HOLD, SHUTDOWN
        5, 3, _, _, 5, 5, _, _,                     // trim, PMIC check
        5, 1, 0x71, 0xc2, 1, 13, 0, 0,             // USB_CHARGER, start
        1, 5, _, _, 1, 15, _, _,                    // PMIC check, PS_HOLD
        1, 8, 0, 0, 3, 14, 0, 0,                   // no warm reset, success
    ])
}

fn snapshot(banks: [&File; 2]) -> Option<[u8; TAIL]> {
    let header = || {
        let mut data = [0; 3];
        banks[0].read_exact_at(&mut data, 0x45).ok()?;
        Some(data)
    };
    let before @ [1, address @ 0x4b..=0xbf, bank @ 0..=1] = header()? else { return None };
    let cursor = bank as usize * BANK + address as usize - START;
    let mut offset = (cursor + CAPACITY - TAIL) % CAPACITY;
    let mut events = [0; TAIL];
    let mut remaining = &mut events[..];
    while !remaining.is_empty() {
        let index = offset % BANK;
        let count = remaining.len().min(BANK - index);
        banks[offset / BANK].read_exact_at(&mut remaining[..count], (START + index) as u64).ok()?;
        remaining = &mut remaining[count..];
        offset = (offset + count) % CAPACITY;
    }
    (header()? == before).then_some(events)
}

pub(super) fn usb_start(root: &Path) -> Option<bool> {
    let dt = root.join(super::DEVICE_TREE).join("soc");
    let log = dt.join("pmic-pon-log");
    let pmic = dt.join("qcom,spmi@c42d000/qcom,pmk8550@0");
    let nodes = [pmic.join("sdam@7400"), pmic.join("sdam@7500")];
    let handles = fs::read(log.join("nvmem")).ok()?;
    if fs::read(log.join("compatible")).ok()? != b"qcom,pmic-pon-log\0"
        || fs::read(log.join("nvmem-names")).ok()? != b"pon_log0\0pon_log1\0"
        || handles.len() != 8 || handles[..4] == handles[4..]
    {
        return None;
    }
    for (node, handle) in nodes.iter().zip(handles.chunks_exact(4)) {
        if handle == [0; 4] || handle == [0xff; 4] || fs::read(node.join("phandle")).ok()? != handle {
            return None;
        }
    }

    // Generators precede udev coldplug. Load just the signed SDAM provider
    // already present in the initramfs, without any install hooks or polling.
    if root == Path::new("/") && !Path::new("/sys/module/nvmem_qcom_spmi_sdam").exists() {
        if !std::process::Command::new("/usr/bin/modprobe")
            .args(["--ignore-install", "nvmem_qcom_spmi_sdam"]).status().ok()?.success()
        {
            return None;
        }
    }
    let mut banks = [None, None];
    for entry in fs::read_dir(root.join("sys/bus/nvmem/devices")).ok()? {
        let entry = entry.ok()?;
        if !entry.file_name().as_encoded_bytes().starts_with(b"spmi_sdam") { continue; }
        let Ok(node) = entry.path().join("of_node").canonicalize() else { continue };
        let Some(i) = nodes.iter().position(|n| *n == node) else { continue };
        let file = File::open(entry.path().join("nvmem")).ok()?;
        if file.metadata().ok()?.len() != 0xc0 || banks[i].replace(file).is_some() {
            return None;
        }
    }
    let [Some(first), Some(second)] = banks else { return None };
    Some(cold_usb(&snapshot([&first, &second])?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::FromRawFd;

    #[test]
    fn reads_across_both_bank_boundaries_and_rejects_short_banks() {
        let banks = [0, 1].map(|_| {
            let fd = unsafe { libc::memfd_create(c"pon".as_ptr(), libc::MFD_CLOEXEC) };
            assert!(fd >= 0);
            // The successful syscall transfers a unique descriptor to File.
            unsafe { File::from_raw_fd(fd) }
        });
        let files = [&banks[0], &banks[1]];
        for (index, file) in files.iter().enumerate() {
            let data: [u8; BANK] = std::array::from_fn(|i| (index * BANK + i) as u8);
            file.write_all_at(&data, START as u64).unwrap();
        }
        for cursor in 0..CAPACITY {
            let header = [1, (START + cursor % BANK) as u8, (cursor / BANK) as u8];
            banks[0].write_all_at(&header, 0x45).unwrap();
            let expected = std::array::from_fn(|i| ((cursor + CAPACITY - TAIL + i) % CAPACITY) as u8);
            assert_eq!(snapshot(files), Some(expected));
        }
        banks[1].set_len(START as u64).unwrap();
        assert!(snapshot(files).is_none());
    }
}
