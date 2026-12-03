// SPDX-License-Identifier: MIT

use std::env;
use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use ukectl::tui::{Catalog, Parameters};

fn validated_pair(words: &[OsString]) -> Option<(&str, &str)> {
    let [start, end] = words else { return None };
    let (start, end) = (start.to_str()?, end.to_str()?);
    if [start, end].iter().any(|word| word.len() > 3 || word.starts_with('0')) {
        return None;
    }
    let parameters = Parameters::from([
        ("start".into(), start.into()),
        ("end".into(), end.into()),
    ]);
    Catalog::load().ok()?.review("charge.thresholds", &parameters).ok()?;
    Some((start, end))
}

fn main() -> ExitCode {
    let words: Vec<_> = env::args_os().skip(1).collect();
    let Some((start, end)) = validated_pair(&words) else { return ExitCode::from(64) };
    if unsafe { libc::geteuid() } != 0 {
        return ExitCode::from(77);
    }
    let error = Command::new("/usr/bin/uke-control")
        .args(["--json", "charge", "thresholds", start, end])
        .env_clear()
        .exec();
    eprintln!("Could not start Uke Control: {error}");
    ExitCode::from(69)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_one_catalog_validated_pair() {
        let accepts = |words: &[&str]| {
            let words: Vec<_> = words.iter().map(|word| OsString::from(*word)).collect();
            validated_pair(&words).is_some()
        };
        assert!(accepts(&["50", "55"]));
        assert!(accepts(&["95", "100"]));
        for words in [
            &["80", "70"][..], &["70", "70"], &["0", "100"], &["49", "80"],
            &["70", "101"], &["--json", "80"], &["70", "80", "extra"], &["70"],
            &["070", "80"], &["7 0", "80"],
        ] {
            assert!(!accepts(words), "{words:?}");
        }
    }
}
