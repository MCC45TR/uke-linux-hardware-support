// SPDX-License-Identifier: MIT
// Desktop integration test launched only from usb-adb-host.sh.
use std::io;
fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(denied())
    }
}
mod adb {
    include!("adb.rs");
    #[cfg(test)]
    mod handshake {
        use super::*;
        use std::os::fd::OwnedFd;
        use std::os::unix::net::UnixStream;
        use std::process::{Command, Stdio};
        fn fd(stream: UnixStream) -> File {
            File::from(OwnedFd::from(stream))
        }
        #[test]
        fn host() {
            assert_eq!(
                std::env::var("ADB_SERVER_SOCKET").unwrap(),
                "localfilesystem:/tmp/usb-test-server"
            );
            let listen = std::os::unix::net::UnixListener::bind("/tmp/test").unwrap();
            let (mut events, ep) = UnixStream::pair().unwrap();
            let (parent, child) = UnixDatagram::pair().unwrap();
            let dir = File::open("share").unwrap();
            let th = std::thread::spawn(move || {
                let (device, _) = listen.accept().unwrap();
                eprintln!("accepted");
                let result = run(
                    fd(ep),
                    fd(device.try_clone().unwrap()),
                    fd(device),
                    child,
                    vec![],
                    dir,
                );
                eprintln!("worker: {result:?}");
            });
            events
                .write_all(&[0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0])
                .unwrap();
            let mut server = Command::new("adb")
                .args(["connect", "localfilesystem:/tmp/test"])
                .spawn()
                .unwrap();
            let mut key = [0; 524];
            parent
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            assert_eq!(parent.recv(&mut key).unwrap(), 524);
            let data = std::fs::read("/tmp/.android/adbkey.pub").unwrap();
            assert_eq!(key, parse_key(&data).unwrap());
            let status = Command::new("adb").arg("devices").output().unwrap();
            assert!(
                String::from_utf8_lossy(&status.stdout).contains("unauthorized"),
                "{status:?}"
            );
            eprintln!("proof OK");
            parent.send(b"Y").unwrap();
            assert_eq!(parent.recv(&mut key).unwrap(), 1);
            assert_eq!(key[0], b'A');
            assert!(server.wait().unwrap().success());
            let call = |args: &[&str]| {
                let out = Command::new("adb")
                    .args(args)
                    .stdin(Stdio::null())
                    .output()
                    .unwrap();
                eprintln!("{args:?} {:?}", out);
                out
            };
            call(&["devices"]);
            assert_eq!(call(&["shell", "uname", "-s"]).stdout, b"Linux\n");
            for _ in 0..6 {
                assert_eq!(call(&["shell", "uname", "-r"]).stdout, std::fs::read("/proc/sys/kernel/osrelease").unwrap());
            }
            assert!(!call(&["root"]).status.success());
            let payload = (0..1_048_619).map(|i| (i % 251) as u8).collect::<Vec<_>>();
            std::fs::write("/tmp/host", &payload).unwrap();
            assert!(call(&["push", "/tmp/host", "/sdcard/tablet.txt"])
                .status
                .success());
            assert!(call(&["pull", "/sdcard/tablet.txt", "/tmp/pull"])
                .status
                .success());
            assert_eq!(std::fs::read("/tmp/pull").unwrap(), payload);
            for reverse in [false, true] {
                let mode = if reverse { "reverse" } else { "forward" };
                let sink = std::net::TcpListener::bind(("127.0.0.1", 17781)).unwrap();
                assert!(call(&[mode, "tcp:17782", "tcp:17781"]).status.success());
                let mut client = std::net::TcpStream::connect(("127.0.0.1", 17782)).unwrap();
                client.write_all(b"USB").unwrap();
                let (mut remote, _) = sink.accept().unwrap();
                let mut msg = [0u8; 3];
                remote.read_exact(&mut msg).unwrap();
                assert_eq!(&msg, b"USB");
                remote.write_all(b"ADB").unwrap();
                client.read_exact(&mut msg).unwrap();
                assert_eq!(&msg, b"ADB");
                drop(remote);
                drop(client);
                std::thread::sleep(std::time::Duration::from_millis(150));
                assert!(call(&[mode, "--remove", "tcp:17782"]).status.success());
            }
            eprintln!("PASS adb client USB transport simulation");
            call(&["disconnect"]);
            th.join().unwrap();
        }
    }
}
