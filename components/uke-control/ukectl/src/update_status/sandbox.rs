// SPDX-License-Identifier: MIT

use libc::{sock_filter, sock_fprog};
use std::ptr;

#[cfg(target_arch = "aarch64")]
const AUDIT_ARCH: u32 = 0xc000_00b7;
#[cfg(target_arch = "x86_64")]
const AUDIT_ARCH: u32 = 0xc000_003e;

// Offsets of seccomp_data.nr, .arch, and the low words of .args on these ABIs.
const NR: u32 = 0;
const ARCH: u32 = 4;
const ARG0: u32 = 16;
const ARG1: u32 = 24;
const ARG2: u32 = 32;
const ARG3: u32 = 40;
const READ_WRITE_FLAGS: u32 = (libc::O_ACCMODE | libc::O_CREAT | libc::O_TRUNC | libc::O_APPEND
    | (libc::O_TMPFILE & !libc::O_DIRECTORY)) as u32;
const DENIED: u32 = libc::SECCOMP_RET_ERRNO | libc::EPERM as u32;

fn instruction(code: u32, k: u32) -> sock_filter {
    sock_filter { code: code as u16, jt: 0, jf: 0, k }
}

fn load(offset: u32) -> sock_filter {
    instruction(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, offset)
}

fn equal(value: u32, yes: u8, no: u8) -> sock_filter {
    sock_filter { jt: yes, jf: no, ..instruction(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, value) }
}

fn ret(value: u32) -> sock_filter {
    instruction(libc::BPF_RET | libc::BPF_K, value)
}

fn rule(filter: &mut Vec<sock_filter>, syscall: libc::c_long, body: impl AsRef<[sock_filter]>) {
    // The branch skips a complete rule. Every matched rule returns directly.
    let body = body.as_ref();
    filter.push(equal(syscall as u32, 0, body.len().try_into().expect("bounded syscall rule")));
    filter.extend_from_slice(body);
}

fn filter() -> Vec<sock_filter> {
    let allow = ret(libc::SECCOMP_RET_ALLOW);
    let deny = ret(DENIED);
    let stdout = libc::STDOUT_FILENO as u32;
    let stderr = libc::STDERR_FILENO as u32;
    let mut filter = vec![
        load(ARCH), equal(AUDIT_ARCH, 1, 0), ret(libc::SECCOMP_RET_KILL_PROCESS), load(NR),
    ];
    for syscall in [
        libc::SYS_read, libc::SYS_pread64, libc::SYS_close, libc::SYS_lseek,
        libc::SYS_fstat, libc::SYS_newfstatat, libc::SYS_statx, libc::SYS_readlinkat,
        libc::SYS_uname, libc::SYS_getuid, libc::SYS_geteuid, libc::SYS_getgid, libc::SYS_getegid,
        libc::SYS_getpid, libc::SYS_gettid, libc::SYS_getrandom, libc::SYS_clock_gettime,
        libc::SYS_brk, libc::SYS_mprotect, libc::SYS_munmap, libc::SYS_mremap, libc::SYS_madvise,
        libc::SYS_futex, libc::SYS_sched_yield, libc::SYS_rt_sigreturn, libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask, libc::SYS_sigaltstack, libc::SYS_exit, libc::SYS_exit_group,
    ] {
        rule(&mut filter, syscall, [allow]);
    }
    #[cfg(target_arch = "x86_64")]
    for syscall in [libc::SYS_stat, libc::SYS_lstat, libc::SYS_readlink] {
        rule(&mut filter, syscall, [allow]);
    }
    rule(&mut filter, libc::SYS_openat, [
        load(ARG2), instruction(libc::BPF_ALU | libc::BPF_AND | libc::BPF_K, READ_WRITE_FLAGS),
        equal(0, 0, 1), allow, deny,
    ]);
    rule(&mut filter, libc::SYS_mmap, [
        load(ARG3), instruction(libc::BPF_ALU | libc::BPF_AND | libc::BPF_K, libc::MAP_TYPE as u32),
        equal(libc::MAP_PRIVATE as u32, 0, 1), allow, deny,
    ]);
    for syscall in [libc::SYS_write, libc::SYS_writev] {
        rule(&mut filter, syscall, [
            load(ARG0), equal(stdout, 1, 0), equal(stderr, 0, 1), allow, deny,
        ]);
    }
    let mut ioctl = vec![load(ARG1)];
    // Linux block geometry getters used by libfdisk. Unknown ioctl requests are denied.
    for getter in [
        0x125e, // BLKROGET
        0x1260, // BLKGETSIZE
        0x1268, // BLKSSZGET
        0x8008_1272, // BLKGETSIZE64
        0x1278, // BLKIOMIN
        0x1279, // BLKIOOPT
        0x127a, // BLKALIGNOFF
        0x127b, // BLKPBSZGET
        0x0301, // HDIO_GETGEO
    ] {
        ioctl.extend([equal(getter, 0, 1), allow]);
    }
    ioctl.extend([
        equal(libc::TIOCGWINSZ as u32, 0, 3), load(ARG0), equal(stdout, 0, 1), allow, deny,
    ]);
    rule(&mut filter, libc::SYS_ioctl, ioctl);
    rule(&mut filter, libc::SYS_flock, [
        load(ARG1), equal((libc::LOCK_SH | libc::LOCK_NB) as u32, 0, 1), allow, deny,
    ]);
    filter.push(deny);
    filter
}

#[repr(C)]
struct CapabilityHeader { version: u32, pid: i32 }

pub(super) fn install() -> Result<(), String> {
    let rules = filter();
    let program = sock_fprog { len: rules.len().try_into().expect("bounded filter"), filter: rules.as_ptr().cast_mut() };
    // Linux capability ABI v3 uses two records of effective, permitted and inheritable bits.
    let header = CapabilityHeader { version: 0x2008_0522, pid: 0 };
    let caps = [[0u32; 3]; 2];
    let fail = || format!("Cannot protect the read-only boot status process: {}", std::io::Error::last_os_error());
    // This is called only by the status entry points, after argument and caller checks.
    unsafe {
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
            || libc::syscall(libc::SYS_capset, ptr::from_ref(&header), caps.as_ptr()) != 0
        {
            return Err(fail());
        }
        let installed = libc::syscall(libc::SYS_seccomp, libc::SECCOMP_SET_MODE_FILTER,
            libc::SECCOMP_FILTER_FLAG_TSYNC, ptr::from_ref(&program));
        if installed < 0 {
            return Err(fail());
        }
        if installed > 0 {
            return Err("A status process thread could not enter the read-only sandbox".into());
        }
    }
    Ok(())
}
