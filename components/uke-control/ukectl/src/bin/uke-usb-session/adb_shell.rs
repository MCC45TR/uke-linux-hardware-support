// SPDX-License-Identifier: MIT
// Android shell protocol v2. The shell frame stream can span ADB WRTE packets.
use super::*;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::Command;

pub(super) struct Spec<'a> {
    pub command: &'a str,
    pub pty: bool,
    pub term: &'a str,
}

pub(super) fn parse(service: &str) -> Option<Spec<'_>> {
    let (options, command) = service.strip_prefix("shell,")?.split_once(':')?;
    let mut v2 = false;
    let mut pty = command.is_empty();
    let mut term = "xterm-256color";
    for option in options.split(',') {
        match option {
            "v2" => v2 = true,
            "pty" => pty = true,
            "raw" => pty = false,
            other => {
                let value = other.strip_prefix("TERM=")?;
                if (1..=64).contains(&value.len())
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_+.".contains(&b))
                {
                    term = value;
                }
            }
        }
    }
    v2.then_some(Spec { command, pty, term })
}

fn resize(data: &[u8]) -> Option<libc::winsize> {
    let s = std::str::from_utf8(data).ok()?.trim_end_matches('\0');
    let (rows, tail) = s.split_once('x')?;
    let (cols, pixels) = tail.split_once(',')?;
    let (x, y) = pixels.split_once('x')?;
    let size = libc::winsize {
        ws_row: rows.parse().ok()?,
        ws_col: cols.parse().ok()?,
        ws_xpixel: x.parse().ok()?,
        ws_ypixel: y.parse().ok()?,
    };
    (size.ws_row > 0 && size.ws_col > 0).then_some(size)
}

fn pty_pair() -> io::Result<(File, File)> {
    let (mut master, mut slave) = (-1, -1);
    let size = libc::winsize {
        ws_row: 30,
        ws_col: 100,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    check(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                &size,
            )
        } == 0,
    )?;
    let pair = unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
    for fd in [master, slave] {
        check(unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == 0)?;
    }
    Ok(pair)
}
fn pipe_pair() -> io::Result<(File, File)> {
    let (a, b) = UnixStream::pair()?;
    Ok((File::from(OwnedFd::from(a)), File::from(OwnedFd::from(b))))
}

struct Channel {
    output: Option<File>,
    errors: Option<File>,
    input: Option<File>,
    pty: bool,
    v2: bool,
}
impl Channel {
    fn consume(&mut self, bytes: &mut Vec<u8>) -> io::Result<()> {
        while !bytes.is_empty() {
            let (id, offset, len) = if self.v2 {
                if bytes.len() < 5 {
                    break;
                }
                let len = u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize;
                check(len <= 65536)?;
                if bytes.len() < 5 + len {
                    break;
                }
                (bytes[0], 5, len)
            } else {
                (0, 0, bytes.len())
            };
            let data = &bytes[offset..offset + len];
            match id {
                0 => {
                    if let Some(input) = &mut self.input {
                        if let Err(e) = input.write_all(data) {
                            if e.kind() != io::ErrorKind::BrokenPipe {
                                return Err(e);
                            }
                            self.input = None;
                        }
                    }
                }
                4 if len == 0 => {
                    if !self.pty {
                        self.input = None;
                    }
                }
                5 => {
                    if self.pty {
                        if let (Some(size), Some(master)) = (resize(data), &self.input) {
                            if unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ, &size) }
                                < 0
                            {
                                return Err(io::Error::last_os_error());
                            }
                        }
                    }
                }
                _ => return Err(denied()),
            }
            bytes.drain(..offset + len);
        }
        Ok(())
    }

    fn relay(&mut self, link: &mut Link<File, File>) -> io::Result<()> {
        let mut data = [0; MAX - 5];
        while self.output.is_some() || self.errors.is_some() {
            self.consume(&mut link.buffer)?;
            let fd = |f: &Option<File>| f.as_ref().map_or(-1, AsRawFd::as_raw_fd);
            let mut fds = [link.input.as_raw_fd(), fd(&self.output), fd(&self.errors)].map(|fd| {
                libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                }
            });
            if unsafe { libc::poll(fds.as_mut_ptr(), 3, -1) } < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            if fds[0].revents != 0 {
                link.pump(false)?;
            }
            for (i, file) in [&mut self.output, &mut self.errors].into_iter().enumerate() {
                if fds[i + 1].revents == 0 {
                    continue;
                }
                let Some(src) = file.as_mut() else { continue };
                let n = match src.read(&mut data) {
                    Ok(n) => n,
                    Err(e) if self.pty && e.raw_os_error() == Some(libc::EIO) => 0,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                };
                if n == 0 {
                    *file = None;
                } else if self.v2 {
                    frame(link, 1 + i as u8, &data[..n])?;
                } else {
                    link.write(&data[..n])?;
                }
            }
        }
        Ok(())
    }
}
fn frame(link: &mut Link<File, File>, id: u8, data: &[u8]) -> io::Result<()> {
    let mut buf = Vec::with_capacity(5 + data.len());
    buf.push(id);
    buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
    buf.extend_from_slice(data);
    link.write(&buf)
}

pub(super) fn run(
    link: &mut Link<File, File>,
    home: &File,
    spec: Spec<'_>,
    v2: bool,
) -> io::Result<()> {
    let proc = isolation::command(home, spec.pty.then_some(spec.term), spec.command);
    relay_process(link, proc, spec.pty, v2)
}

// The transport test also runs on builders that prohibit nested namespaces.
// The desktop integration test exercises the actual sandbox with a real client.
#[cfg(test)]
pub(super) fn test_uname(link: &mut Link<File, File>) -> io::Result<()> {
    let mut cmd = Command::new("/usr/bin/uname");
    cmd.arg("-r");
    relay_process(link, cmd, false, false)
}

fn relay_process(
    link: &mut Link<File, File>,
    mut proc: Command,
    pty: bool,
    v2: bool,
) -> io::Result<()> {
    let (output, stdout) = if pty { pty_pair()? } else { pipe_pair()? };
    let (input, stdin) = if pty {
        (output.try_clone()?, stdout.try_clone()?)
    } else {
        pipe_pair()?
    };
    let (errors, stderr) = if v2 && !pty {
        let (a, b) = pipe_pair()?;
        (Some(a), b)
    } else {
        (None, stdout.try_clone()?)
    };
    proc.stdin(stdin).stdout(stdout).stderr(stderr);
    unsafe {
        proc.pre_exec(move || {
            if pty {
                check(libc::setsid() > 0 && libc::ioctl(0, libc::TIOCSCTTY, 0) == 0)?;
            }
            check(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == 0)
        });
    }
    let mut child = proc.spawn()?;
    drop(proc);
    let mut channel = Channel {
        output: Some(output),
        errors,
        input: Some(input),
        pty,
        v2,
    };
    let result = channel.relay(link);
    drop(channel);
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    if v2 {
        let code = status
            .code()
            .unwrap_or_else(|| 128 + status.signal().unwrap_or(0));
        frame(link, 3, &[code as u8])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_and_window() {
        let spec = parse("shell,v2,TERM=xterm-kitty,pty:").unwrap();
        assert!(spec.pty && spec.command.is_empty());
        assert_eq!(spec.term, "xterm-kitty");
        assert_eq!(
            parse("shell,v2,TERM=../../bad,raw:true").unwrap().term,
            "xterm-256color"
        );
        assert!(parse("shell,raw:cmd").is_none());
        let size = resize(b"41x141,900x500\0").unwrap();
        assert_eq!((size.ws_row, size.ws_col), (41, 141));
        assert!(resize(b"0x0,0x0").is_none());
    }
}
