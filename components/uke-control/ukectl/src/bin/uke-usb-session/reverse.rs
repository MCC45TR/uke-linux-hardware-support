// SPDX-License-Identifier: MIT
// This is the device end of 'adb reverse'. Never listen for an ADB transport.
use super::*;
use std::net::{Ipv4Addr, TcpListener};
#[derive(Default)]
pub(super) struct Reverse(Option<(TcpListener, u16, u16)>);
fn parse(text: &str) -> io::Result<u16> {
    port(text.strip_prefix("tcp:").ok_or_else(denied)?)
}
impl Reverse {
    fn change(&mut self, cmd: &str) -> io::Result<Vec<u8>> {
        if cmd == "list-forward" {
            let rows = self
                .0
                .as_ref()
                .map(|(_, a, b)| format!("UsbFfs tcp:{a} tcp:{b}\n"))
                .unwrap_or_default();
            return Ok(format!("{:04x}{rows}", rows.len()).into_bytes());
        }
        if cmd == "killforward-all" {
            self.0 = None
        } else if let Some(arg) = cmd.strip_prefix("killforward:") {
            let p = parse(arg)?;
            check(self.0.as_ref().is_some_and(|s| s.1 == p))?;
            self.0 = None;
        } else {
            let arg = cmd.strip_prefix("forward:").ok_or_else(denied)?;
            let (a, b) = arg
                .trim_start_matches("norebind:")
                .split_once(';')
                .ok_or_else(denied)?;
            let (local, remote) = (parse(a)?, parse(b)?);
            if let Some((_, existing, to)) = &mut self.0 {
                check(!arg.starts_with("norebind:") && *existing == local)?;
                *to = remote;
            } else {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, local))?;
                listener.set_nonblocking(true)?;
                self.0 = Some((listener, local, remote));
            }
        }
        Ok(b"OKAY".to_vec())
    }
    pub(super) fn command(&mut self, cmd: &str) -> Vec<u8> {
        self.change(cmd)
            .unwrap_or_else(|_| b"FAIL000eInvalid tunnel".to_vec())
    }
    pub(super) fn ready(&self, link: &mut Link<File, File>) -> io::Result<bool> {
        let Some((listener, _, target)) = &self.0 else {
            return Ok(false);
        };
        let mut fds = [listener.as_raw_fd(), link.input.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        check(unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } > 0)?;
        if fds[1].revents != 0 {
            return Ok(false);
        }
        let (stream, _) = listener.accept()?;
        link.local = link.local.checked_add(1).ok_or_else(denied)?;
        link.send(b"OPEN", link.local, 0, format!("tcp:{target}\0").as_bytes())?;
        let p = packet(&mut link.input)?;
        if p.cmd == *b"CLSE" {
            return Ok(true);
        }
        check(p.cmd == *b"OKAY" && p.b == link.local && p.a != 0)?;
        link.remote = p.a;
        link.closed = false;
        link.buffer.clear();
        let _ = link.relay(stream.try_clone()?, stream);
        link.reply(b"CLSE", &[])?;
        Ok(true)
    }
}
#[test]
fn only_loopback_user_ports() {
    let mut reverse = Reverse::default();
    for request in [
        "forward:tcp:123;tcp:2222",
        "forward:local:foo;tcp:2222",
        "forward:tcp:1234;tcp:22",
        "forward:tcp:1234;tcp:somehost:9999",
    ] {
        assert!(reverse.command(request).starts_with(b"FAIL"))
    }
    assert_eq!(reverse.command("list-forward"), b"0000");
}
