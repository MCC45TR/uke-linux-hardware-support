// SPDX-License-Identifier: MIT
// Runs as the desktop user. Only the installed broker can grant access.
use super::*;
use std::process::Child;
use std::sync::{Mutex, MutexGuard};

const PROMPT: &str = "/run/uke-usb-events/prompt";
static DIALOG: Mutex<()> = Mutex::new(());
pub(super) fn idle() -> Option<MutexGuard<'static, ()>> {
    let guard = DIALOG.try_lock().ok()?;
    (!Path::new(PROMPT).try_exists().ok()?).then_some(guard)
}
fn labels(hash: &str, tr: bool) -> Option<(&'static str, &'static str, &'static str, String)> {
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let digest = hash
        .as_bytes()
        .chunks(32)
        .map(|row| {
            row.chunks(2)
                .map(|part| std::str::from_utf8(part).unwrap())
                .collect::<Vec<_>>()
                .join(":")
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(if tr {
        ("USB hata ayıklama","Güven","Reddet",format!("Bu bilgisayara güveniyor musunuz?\n\nRSA anahtarının SHA-256 parmak izi\n{digest}\n\nParmak izini bilgisayarla karşılaştırın. Güvendiğiniz bilgisayar ADB açıkken yalıtılmış bir kabukta komut çalıştırabilir. Kişisel dosyalarınız ve masaüstü oturumunuz paylaşılmaz. Bu izin sonraki bağlantılarda da geçerlidir."))
    } else {
        ("USB debugging","Trust","Deny",format!("Trust this computer?\n\nRSA key fingerprint (SHA-256)\n{digest}\n\nCompare the fingerprint with the computer. When ADB is on, this computer can run commands in an isolated shell on this and future connections. Personal files and desktop services stay private."))
    })
}
struct Dialog {
    _guard: MutexGuard<'static, ()>,
    child: Child,
    pid: File,
    hash: String,
    challenge: String,
}
impl Drop for Dialog {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn show() -> Option<Dialog> {
    let guard = DIALOG.lock().ok()?;
    if !Path::new(PROMPT).is_file() {
        return None;
    }
    let state = request(vec!["mode".into()]).ok()?;
    // A newly installed monitor can briefly see the previous broker.
    if state["adb_isolated"].as_bool() != Some(true) {
        return None;
    }
    let hash = state["pending"].as_str()?.to_owned();
    let challenge = state["challenge"].as_str()?.to_owned();
    if challenge.len() != 36 || !state["attached"].as_bool()? || !state["permitted"].as_bool()? {
        return None;
    }
    let tr = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|s| !s.is_empty())
        .is_some_and(|s| s.starts_with("tr"));
    let (title, yes, no, message) = labels(&hash, tr)?;
    let mut child = Command::new("/usr/bin/kdialog")
        .args([
            "--title",
            title,
            "--yes-label",
            yes,
            "--no-label",
            no,
            "--warningyesno",
            &message,
        ])
        .spawn()
        .ok()?;
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, child.id(), 0) as i32 };
    if fd < 0 {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    Some(Dialog {
        _guard: guard,
        child,
        pid: unsafe { File::from_raw_fd(fd) },
        hash,
        challenge,
    })
}
fn run() -> io::Result<()> {
    let raw = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut watch = unsafe { File::from_raw_fd(raw) };
    check(
        unsafe {
            libc::inotify_add_watch(
                raw,
                c"/run/uke-usb-events".as_ptr(),
                libc::IN_MOVED_TO | libc::IN_DELETE,
            )
        } >= 0,
    )?;
    let mut current = show();
    loop {
        let fd = current.as_ref().map_or(-1, |d| d.pid.as_raw_fd());
        let mut fds = [raw, fd].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if fds[0].revents != 0 {
            let mut buf = [0u8; 4096];
            let n = watch.read(&mut buf)?;
            let mut events = &buf[..n];
            let mut changed = false;
            let size = std::mem::size_of::<libc::inotify_event>();
            while events.len() >= size {
                let e = unsafe {
                    std::ptr::read_unaligned(events.as_ptr().cast::<libc::inotify_event>())
                };
                let len = size + e.len as usize;
                check(len <= events.len())?;
                changed |=
                    events[size..len].starts_with(b"prompt\0") || e.mask & libc::IN_Q_OVERFLOW != 0;
                events = &events[len..];
            }
            if changed {
                drop(current.take());
                current = show();
                continue;
            }
        }
        if fds[1].revents != 0 {
            if let Some(mut d) = current.take() {
                let action = if d.child.wait()?.success() {
                    "trust"
                } else {
                    "deny"
                };
                let _ = request(vec![
                    "trusted".into(),
                    action.into(),
                    d.hash.clone(),
                    d.challenge.clone(),
                ]);
            }
        }
    }
}
pub(super) fn start() -> io::Result<()> {
    std::thread::Builder::new()
        .name("uke-adb-trust".into())
        .spawn(|| {
            if let Err(err) = run() {
                eprintln!("USB trust monitor: {err}");
            }
        })?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_active_dialog_prevents_refresh() {
        let _dialog = DIALOG.lock().unwrap();
        assert!(idle().is_none());
    }
    #[test]
    fn fingerprint_is_plain_text() {
        assert!(labels(&"<b>".repeat(22), false).is_none());
        let (_, yes, no, message) = labels(&"A1".repeat(32), true).unwrap();
        assert_eq!((yes, no), ("Güven", "Reddet"));
        assert_eq!(message.matches("A1").count(), 32);
        assert!(message.contains("RSA"));
    }
}
