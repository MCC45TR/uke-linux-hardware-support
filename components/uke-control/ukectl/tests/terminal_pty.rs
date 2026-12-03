// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use ukectl::tui::terminal::{Event, PointerKind, Style, Terminal};

struct Pty {
    master: File,
    slave: File,
    child: Option<Child>,
    original: libc::termios,
    output: Vec<u8>,
}

fn attributes(fd: libc::c_int) -> libc::termios {
    let mut value = MaybeUninit::uninit();
    assert_eq!(unsafe { libc::tcgetattr(fd, value.as_mut_ptr()) }, 0);
    unsafe { value.assume_init() }
}

impl Pty {
    fn open() -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--ignored", "--exact", "pty_child", "--nocapture"])
            .env("UKE_TUI_PTY_CHILD", "1");
        Self::launch(command)
    }

    fn launch(mut command: Command) -> Self {
        let size = libc::winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 };
        let mut master = -1;
        let mut slave = -1;
        assert_eq!(unsafe {
            libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &size)
        }, 0);
        let master = unsafe { File::from_raw_fd(master) };
        let slave = unsafe { File::from_raw_fd(slave) };
        let original = attributes(slave.as_raw_fd());
        assert_eq!(unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) }, 0);
        for descriptor in [master.as_raw_fd(), slave.as_raw_fd()] {
            assert_eq!(unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) }, 0);
        }
        command.env("TERM", "xterm-256color").env("LC_ALL", "C.UTF-8")
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave.try_clone().unwrap()));
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(libc::STDIN_FILENO, libc::TIOCSCTTY, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = Some(command.spawn().unwrap());
        Self { master, slave, child, original, output: Vec::new() }
    }

    fn drain(&mut self) {
        let mut buffer = [0u8; 4096];
        loop {
            match self.master.read(&mut buffer) {
                Ok(0) => return,
                Ok(size) => {
                    self.output.extend_from_slice(&buffer[..size]);
                    assert!(self.output.len() < 512 * 1024);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return,
                Err(error) if error.raw_os_error() == Some(libc::EIO) => return,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => panic!("PTY read: {error}"),
            }
        }
    }

    fn wait_for(&mut self, value: &str) {
        let started = Instant::now();
        loop {
            self.drain();
            if self.output.windows(value.len()).any(|bytes| bytes == value.as_bytes()) { break; }
            assert!(started.elapsed() < Duration::from_secs(4),
                "PTY text missing: {value}. Output: {:?}", String::from_utf8_lossy(&self.output));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn resize(&self, rows: u16, columns: u16) {
        let size = libc::winsize { ws_row: rows, ws_col: columns, ws_xpixel: 0, ws_ypixel: 0 };
        assert_eq!(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) }, 0);
        self.signal(libc::SIGWINCH);
    }

    fn signal(&self, signal: i32) {
        assert_eq!(unsafe { libc::kill(self.child.as_ref().unwrap().id() as i32, signal) }, 0);
    }

    fn finish(mut self) -> ExitStatus {
        let started = Instant::now();
        let status = loop {
            self.drain();
            if let Some(status) = self.child.as_mut().unwrap().try_wait().unwrap() { break status; }
            assert!(started.elapsed() < Duration::from_secs(4),
                "PTY child failed to exit. Output: {:?}", String::from_utf8_lossy(&self.output));
            std::thread::sleep(Duration::from_millis(20));
        };
        self.child = None;
        let restored = attributes(self.slave.as_raw_fd());
        assert_eq!(restored.c_iflag, self.original.c_iflag);
        assert_eq!(restored.c_oflag, self.original.c_oflag);
        assert_eq!(restored.c_cflag, self.original.c_cflag);
        assert_eq!(restored.c_lflag, self.original.c_lflag);
        assert_eq!(restored.c_cc, self.original.c_cc);
        status
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn wide_key_mouse_resize_and_handoff_preserve_termios() {
    let mut pty = Pty::open();
    pty.wait_for("TUI-READY");
    pty.master.write_all("İ".as_bytes()).unwrap();
    pty.wait_for("WIDE-İ");
    pty.master.write_all(b"\x1b[<0;9;7M").unwrap();
    pty.wait_for("PRESSED-6-8");
    pty.master.write_all(b"\x1b[<0;9;7m").unwrap();
    pty.wait_for("RELEASED-6-8");
    pty.resize(29, 93);
    pty.wait_for("SIZE-29-93");
    pty.master.write_all(b"p").unwrap();
    pty.wait_for("HANDOFF-CANONICAL");
    pty.wait_for("AFTER-HANDOFF");
    pty.master.write_all(b"q").unwrap();
    assert_eq!(pty.finish().code(), Some(0));
}

#[test]
fn termination_restores_idle_terminal() {
    let mut pty = Pty::open();
    pty.wait_for("TUI-READY");
    pty.signal(libc::SIGTERM);
    assert_eq!(pty.finish().code(), Some(128 + libc::SIGTERM));
}

#[test]
fn rust_application_reads_a_fixture_and_refuses_saving_in_simulation() {
    let root = std::env::temp_dir().join(format!("uke-rust-tui-pty-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let fixture = root.join("fixture.json");
    std::fs::write(&fixture, br#"{"schema":"org.uke.control.tui-fixture.v1","results":{"nfc.status":{"data":{"sample":"proof-nfc"},"delay_ms":130}}}"#)
        .unwrap();
    let binary = std::env::var_os("UKE_CONTROL_INSTALLED")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_ukectl-cli").into());
    let mut command = Command::new(binary);
    command.args(["tui", "--language", "en", "--start", "nfc.status", "--fixture"]).arg(&fixture);
    let mut terminal = Pty::launch(command);
    terminal.wait_for("SIMULATION");
    terminal.wait_for("NFC provider and radio state");
    terminal.master.write_all(b"\n").unwrap();
    terminal.wait_for("Exit status: 0");
    terminal.wait_for("proof-nfc");
    terminal.master.write_all(b"J").unwrap();
    terminal.wait_for("Readable [J]");
    terminal.wait_for("\"sample\": \"proof-nfc\"");
    terminal.master.write_all(b"s").unwrap();
    terminal.wait_for("Saving is disabled");
    let receipt = root.join("receipt.json");
    assert!(!receipt.exists());
    terminal.master.write_all(b"q").unwrap();
    assert_eq!(terminal.finish().code(), Some(0));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "PTY child exercised by the parent tests"]
fn pty_child() {
    if std::env::var_os("UKE_TUI_PTY_CHILD").is_none() { return; }
    let mut terminal = Terminal::open(true).unwrap();
    terminal.line(0, 0, 80, "TUI-READY", Style::Accent);
    terminal.refresh();
    let mut next = 1;
    loop {
        let lines = match terminal.event(None) {
            Event::Character('q') => break,
            Event::Character('p') => {
                {
                    let pause = terminal.pause().unwrap();
                    assert_ne!(attributes(libc::STDIN_FILENO).c_lflag & libc::ICANON, 0);
                    println!("HANDOFF-CANONICAL");
                    io::stdout().flush().unwrap();
                    drop(pause);
                }
                vec!["AFTER-HANDOFF".into()]
            }
            Event::Character(letter) => vec![format!("WIDE-{letter}")],
            Event::Pointer(events) => events.into_iter().filter_map(|event| {
                let name = match event.kind {
                    PointerKind::Press => "PRESSED",
                    PointerKind::Release => "RELEASED",
                    _ => return None,
                };
                Some(format!("{name}-{}-{}", event.row, event.column))
            }).collect(),
            Event::Resize => {
                let (rows, columns) = terminal.dimensions();
                vec![format!("SIZE-{rows}-{columns}")]
            }
            Event::Interrupted(signal) => {
                drop(terminal);
                std::process::exit(128 + signal);
            }
            Event::Closed => break,
            _ => continue,
        };
        for line in lines {
            terminal.line(next, 0, 80, &line, Style::Plain);
            next += 1;
        }
        terminal.refresh();
    }
}
