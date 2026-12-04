// SPDX-License-Identifier: MIT

use std::env;
use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use uke_control_qt_native::packages::Task;

fn main() -> ExitCode {
    let words: Vec<_> = env::args_os().skip(1).collect();
    if unsafe { libc::geteuid() } != 0 || words.is_empty() {
        return ExitCode::from(77);
    }
    let Some(task) = Task::from_words(&words) else {
        return ExitCode::from(64);
    };
    let _ = Command::new("/usr/bin/uke-control").arg("--json").args(task.control_arguments()).exec();
    ExitCode::from(69)
}

#[cfg(test)]
mod tests {
    use super::Task;

    #[test]
    fn forwards_only_supported_package_operations() {
        let args = |words: &[std::ffi::OsString]| Task::from_words(words).map(Task::control_arguments);
        assert_eq!(args(&["check".into()]), Some(vec!["update", "--check"]));
        assert_eq!(args(&["update".into()]), Some(vec!["update", "--yes"]));
        assert_eq!(args(&["channel".into(), "test".into()]), Some(vec!["channel", "select", "test", "--yes"]));
        assert!(args(&["channel".into(), "other/repo".into()]).is_none());
        assert!(args(&["update".into(), "--releasever=rawhide".into()]).is_none());
    }
}
