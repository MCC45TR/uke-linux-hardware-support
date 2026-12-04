// SPDX-License-Identifier: MIT
// Fixed UFS transport operation and readback from the retained slot-control.hpp.

use std::fs::{self, File, OpenOptions};
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use super::device::{devno, text, Partition};
use super::transaction::{release_token, require, Slot};

const SG_IO: libc::c_ulong = 0x2285;

#[repr(C)]
#[derive(Default)]
struct Query {
    opcode: u8,
    idn: u8,
    index: u8,
    selector: u8,
    reserved_osf: u16,
    length: u16,
    value: u32,
    reserved: [u32; 2],
}

#[repr(C)]
#[derive(Default)]
struct Upiu {
    header: [u32; 3],
    query: Query,
}

#[repr(C)]
struct Request {
    code: u32,
    upiu: Upiu,
}

#[repr(C)]
#[derive(Default)]
struct Reply {
    result: i32,
    payload_received: u32,
    upiu: Upiu,
}

#[repr(C)]
#[derive(Default)]
struct SgIo {
    guard: i32,
    protocol: u32,
    subprotocol: u32,
    request_len: u32,
    request: u64,
    request_tag: u64,
    request_attr: u32,
    request_priority: u32,
    request_extra: u32,
    max_response_len: u32,
    response: u64,
    dout_iovec_count: u32,
    dout_xfer_len: u32,
    din_iovec_count: u32,
    din_xfer_len: u32,
    dout_xferp: u64,
    din_xferp: u64,
    timeout: u32,
    flags: u32,
    usr_ptr: u64,
    spare_in: u32,
    driver_status: u32,
    transport_status: u32,
    device_status: u32,
    retry_delay: u32,
    info: u32,
    duration: u32,
    response_len: u32,
    din_resid: i32,
    dout_resid: i32,
    generated_tag: u64,
    spare_out: u32,
    padding: u32,
}

fn request(
    target: Option<Slot>,
    transfer: &mut impl FnMut(&Request, &mut Reply, &mut SgIo) -> bool,
) -> Result<u32, &'static str> {
    let value = target.map_or(0, |slot| (slot.index() + 1) as u32);
    let opcode = if value == 0 { 3 } else { 4 };
    let header = if value == 0 { 0x0001_0000u32 } else { 0x0081_0000u32 };
    let request = Request {
        code: 0x16,
        upiu: Upiu {
            header: [0x1600_0000u32.to_be(), header.to_be(), 0],
            query: Query { opcode, value: value.to_be(), ..Query::default() },
        },
    };
    let mut reply = Reply::default();
    let mut io = SgIo {
        guard: i32::from(b'Q'), protocol: 0, subprotocol: 2,
        request_len: size_of::<Request>() as u32,
        max_response_len: size_of::<Reply>() as u32,
        timeout: 5000,
        ..SgIo::default()
    };
    require(transfer(&request, &mut reply, &mut io) && io.info == 0 && io.device_status == 0
        && io.transport_status == 0 && io.driver_status == 0 && reply.result == 0
        && io.response_len >= size_of::<Reply>() as u32 && u32::from_be(reply.upiu.header[0]) >> 24 == 0x36
        && u32::from_be(reply.upiu.header[1]) & 0xffff == 0 && reply.upiu.query.opcode == opcode
        && reply.upiu.query.idn == 0, "UFS boot LUN query failed")?;
    Ok(u32::from_be(reply.upiu.query.value))
}

fn query(transfer: &mut impl FnMut(&Request, &mut Reply, &mut SgIo) -> bool) -> Result<Slot, &'static str> {
    match request(None, transfer)? {
        1 => Ok(Slot::A),
        2 => Ok(Slot::B),
        _ => Err("Invalid UFS boot LUN response"),
    }
}

fn select(slot: Slot, transfer: &mut impl FnMut(&Request, &mut Reply, &mut SgIo) -> bool) -> Result<(), &'static str> {
    request(Some(slot), transfer)?;
    require(query(transfer)? == slot, "UFS boot LUN readback differs")
}

pub(crate) struct BootLun(File);

impl BootLun {
    pub(crate) fn open(partition: &Partition) -> Result<Self, String> {
        let mut endpoint = None;
        for entry in fs::read_dir("/sys/class/bsg").map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|name| name.starts_with("ufs-bsg")) else { continue };
            let physical = entry.path().canonicalize().map_err(|error| error.to_string())?;
            if !physical.starts_with(partition.controller()) || physical == partition.controller() {
                continue;
            }
            require(endpoint.is_none() && release_token(name), "Ambiguous UFS BSG endpoint")?;
            endpoint = Some((name.to_owned(), devno(&text(&entry.path().join("dev"), 64)?)?));
        }
        let (name, number) = endpoint.ok_or("UFS BSG endpoint unavailable")?;
        let file = OpenOptions::new().read(true).write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(Path::new("/dev/bsg").join(name)).map_err(|error| error.to_string())?;
        let meta = file.metadata().map_err(|error| error.to_string())?;
        require(meta.file_type().is_char_device() && meta.rdev() == number, "UFS BSG identity changed")?;
        Ok(Self(file))
    }

    pub(crate) fn query(&self) -> Result<Slot, &'static str> {
        query(&mut |request, reply, io| self.transfer(request, reply, io))
    }

    pub(crate) fn select(&self, slot: Slot) -> Result<(), &'static str> {
        select(slot, &mut |request, reply, io| self.transfer(request, reply, io))
    }

    fn transfer(&self, request: &Request, reply: &mut Reply, io: &mut SgIo) -> bool {
        io.request = std::ptr::from_ref(request) as usize as u64;
        io.response = std::ptr::from_mut(reply) as usize as u64;
        unsafe { libc::ioctl(self.0.as_raw_fd(), SG_IO, io) == 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn keeps_native_layout_and_requires_independent_readback_after_selection() {
        assert_eq!(size_of::<SgIo>(), 160);
        assert_eq!(size_of::<Request>(), 36);
        assert_eq!(size_of::<Reply>(), 40);
        assert_eq!(offset_of!(Request, upiu), 4);
        assert_eq!(offset_of!(Reply, upiu), 8);
        assert_eq!(offset_of!(SgIo, response_len), 132);
        let mut calls = 0;
        let mut transport = |request: &Request, reply: &mut Reply, io: &mut SgIo| {
            calls += 1;
            assert_eq!(request.code, 0x16);
            assert_eq!(io.timeout, 5000);
            assert_eq!(io.subprotocol, 2);
            assert_eq!(request.upiu.query.opcode, if calls == 1 { 4 } else { 3 });
            assert_eq!(u32::from_be(request.upiu.query.value), if calls == 1 { 2 } else { 0 });
            reply.upiu.header[0] = 0x3600_0000u32.to_be();
            reply.upiu.query.opcode = request.upiu.query.opcode;
            reply.upiu.query.value = 1u32.to_be();
            io.response_len = size_of::<Reply>() as u32;
            true
        };
        assert_eq!(select(Slot::B, &mut transport), Err("UFS boot LUN readback differs"));
        assert_eq!(calls, 2);
    }

    #[test]
    fn rejects_short_and_wrong_opcode_replies() {
        let mut transfer = |request: &Request, reply: &mut Reply, io: &mut SgIo| {
            reply.upiu.header[0] = 0x3600_0000u32.to_be();
            reply.upiu.query.opcode = request.upiu.query.opcode ^ 1;
            io.response_len = size_of::<Reply>() as u32 - 1;
            true
        };
        assert_eq!(query(&mut transfer), Err("UFS boot LUN query failed"));
    }
}
