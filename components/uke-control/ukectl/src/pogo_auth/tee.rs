// SPDX-License-Identifier: MIT
// Opaque MINK object ABI from the retained headers and Uke authentication client.

use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::ptr::{self, from_ref};

use super::protocol::{require, token, Request, Secret};

const IMAGE_SIZE: usize = 147_544;
const RELEASE: u32 = 0xffff;

type Invoke = unsafe extern "C" fn(*mut c_void, u32, *mut Argument, u32) -> i32;

#[derive(Clone, Copy)]
#[repr(C)]
struct Object {
    invoke: Option<Invoke>,
    context: *mut c_void,
}

impl Object {
    const NULL: Self = Self { invoke: None, context: ptr::null_mut() };
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Input { data: *const c_void, size: usize }

#[derive(Clone, Copy)]
#[repr(C)]
struct Output { data: *mut c_void, size: usize }

#[derive(Clone, Copy)]
#[repr(C)]
union Argument { input: Input, output: Output, object: Object }

impl Argument {
    const NULL: Self = Self { object: Object::NULL };

    fn input(data: &[u8]) -> Self {
        Self { input: Input { data: data.as_ptr().cast(), size: data.len() } }
    }

    fn word(data: &u32) -> Self {
        Self { input: Input { data: from_ref(data).cast(), size: size_of::<u32>() } }
    }

    fn output(data: &mut [u8]) -> Self {
        Self { output: Output { data: data.as_mut_ptr().cast(), size: data.len() } }
    }
}

const fn counts(input: u32, output: u32, objects_in: u32, objects_out: u32) -> u32 {
    input | (output << 4) | (objects_in << 8) | (objects_out << 12)
}

struct Reference(Object);

impl Reference {
    fn require(&self) -> io::Result<()> {
        require(self.0.invoke.is_some(), "TEE returned no authentication object")
    }

    fn call(&self, operation: u32, args: &mut [Argument], counts: u32) -> io::Result<i32> {
        let invoke = self.0.invoke.ok_or_else(|| io::Error::other("TEE returned no authentication object"))?;
        // The caller describes exactly the slots and pointed-to buffers present in args.
        Ok(unsafe { invoke(self.0.context, operation, args.as_mut_ptr(), counts) })
    }
}

impl Drop for Reference {
    fn drop(&mut self) {
        if let Some(invoke) = self.0.invoke {
            unsafe { invoke(self.0.context, RELEASE, ptr::null_mut(), 0); }
        }
    }
}

type Root = unsafe extern "C" fn(*mut Object) -> i32;
type Client = unsafe extern "C" fn(Object, *mut Object) -> i32;

#[cfg(feature = "pogo-auth-runtime")]
#[link(name = "uke_pogo_mink", kind = "static")]
#[link(name = "qcomtee")]
extern "C" {
    fn MinkCom_getRootEnvObject(object: *mut Object) -> i32;
    fn MinkCom_getClientEnvObject(root: Object, object: *mut Object) -> i32;
}

pub(super) struct Transport {
    // Rust drops fields in declaration order. The child objects release first.
    app: Reference,
    _loader: Reference,
    _client: Reference,
    _root: Reference,
}

impl Transport {
    #[cfg(feature = "pogo-auth-runtime")]
    pub(super) fn open(admitted_image: &[u8]) -> io::Result<Self> {
        Self::open_with(admitted_image, MinkCom_getRootEnvObject, MinkCom_getClientEnvObject)
    }

    fn open_with(image: &[u8], get_root: Root, get_client: Client) -> io::Result<Self> {
        require(image.len() == IMAGE_SIZE, "Wrong authentication image size")?;
        let mut root = Reference(Object::NULL);
        require(unsafe { get_root(&mut root.0) } == 0, "Cannot obtain the QTEE root environment")?;
        root.require()?;
        let mut client = Reference(Object::NULL);
        require(unsafe { get_client(root.0, &mut client.0) } == 0, "Cannot register the QTEE authentication client")?;
        client.require()?;
        let loader_uid = 122u32;
        let mut open = [Argument::word(&loader_uid), Argument::NULL];
        let status = client.call(0, &mut open, counts(1, 0, 0, 1))?;
        let loader = Reference(unsafe { open[1].object });
        require(status == 0, "Cannot obtain the QSEE-compatible app loader")?;
        loader.require()?;
        let mut distribution = Secret::<128>::default();
        let mut load = [Argument::input(image), Argument::input(b"devauth\0"), Argument::output(&mut distribution.0), Argument::NULL];
        let status = loader.call(1, &mut load, counts(2, 1, 0, 1))?;
        let app = Reference(unsafe { load[3].object });
        require(status == 0 && unsafe { load[2].output.size } <= distribution.0.len(), "QTEE refused the exact Uke authentication image")?;
        app.require()?;
        Ok(Self { app, _loader: loader, _client: client, _root: root })
    }

    pub(super) fn issue(&self, request: &Request) -> io::Result<Secret<16>> {
        let input = request.command();
        let initial_response = Secret::<128>::default();
        let mut request_output = Secret::<128>::default();
        let mut response = Secret([0xff; 128]);
        let is_64_bit = 1u32;
        let mut args = [Argument::NULL; 10];
        args[0] = Argument::input(&input.0);
        args[1] = Argument::input(&initial_response.0);
        args[2] = Argument { input: Input { data: ptr::null(), size: 0 } };
        args[3] = Argument::word(&is_64_bit);
        args[4] = Argument::output(&mut request_output.0);
        args[5] = Argument::output(&mut response.0);
        let status = self.app.call(0, &mut args, counts(4, 2, 4, 0))?;
        require(status == 0, "Authentication TEE call failed; no token was submitted")?;
        let returned_request = unsafe { args[4].output };
        let returned_response = unsafe { args[5].output };
        require(returned_request.data == request_output.0.as_mut_ptr().cast()
            && returned_response.data == response.0.as_mut_ptr().cast()
            && returned_request.size <= request_output.0.len() && (24..=response.0.len()).contains(&returned_response.size),
            "Truncated, replaced or oversized authentication reply")?;
        token(&response.0[..returned_response.size])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static RELEASES: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
        static ERROR: Cell<u8> = const { Cell::new(0) };
    }

    fn fake_object(id: usize) -> Object {
        Object { invoke: Some(fake_invoke), context: id as *mut c_void }
    }

    unsafe extern "C" fn fake_root(object: *mut Object) -> i32 {
        *object = fake_object(1);
        0
    }

    unsafe extern "C" fn fake_client(_: Object, object: *mut Object) -> i32 {
        *object = fake_object(2);
        0
    }

    unsafe extern "C" fn fake_invoke(context: *mut c_void, op: u32, args: *mut Argument, counts: u32) -> i32 {
        let id = context as usize;
        if op == RELEASE {
            RELEASES.with_borrow_mut(|releases| releases.push(id));
            return 0;
        }
        match (id, op, counts) {
            (2, 0, 0x1001) => {
                (*args.add(1)).object = fake_object(3);
                0
            }
            (3, 1, 0x1012) => {
                (*args.add(3)).object = fake_object(4);
                if ERROR.get() == 3 { -1 } else { 0 }
            }
            (4, 0, 0x0424) => {
                let output = &mut (*args.add(5)).output;
                if ERROR.get() == 1 {
                    output.data = ptr::null_mut();
                    return 0;
                }
                let bytes = std::slice::from_raw_parts_mut(output.data.cast::<u8>(), output.size);
                bytes[..4].fill(0);
                bytes[8..24].fill(7);
                output.size = if ERROR.get() == 2 { 23 } else { 24 };
                0
            }
            _ => -1,
        }
    }

    #[test]
    fn owns_mink_objects_through_reverse_teardown_and_checks_reply_witnesses() {
        assert_eq!(size_of::<Object>(), 16);
        assert_eq!(size_of::<Argument>(), 16);
        assert_eq!(std::mem::offset_of!(Object, context), 8);
        let image = vec![0; IMAGE_SIZE];
        let request = Request::parse(b"1 17 000102030405060708090a0b0c0d0e0f 101112131415161718191a1b1c1d1e1f 202122232425262728292a2b2c2d2e2f\n").unwrap();
        let transport = Transport::open_with(&image, fake_root, fake_client).unwrap();
        assert!(transport.issue(&request).unwrap().0 == [7; 16]);
        for mode in [1, 2] {
            ERROR.set(mode);
            assert!(transport.issue(&request).is_err());
        }
        drop(transport);
        assert_eq!(RELEASES.take(), [4, 3, 2, 1]);
        ERROR.set(3);
        assert!(Transport::open_with(&image, fake_root, fake_client).is_err());
        assert_eq!(RELEASES.take(), [4, 3, 2, 1]);
    }
}
