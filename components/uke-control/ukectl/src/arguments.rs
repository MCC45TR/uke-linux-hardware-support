// SPDX-License-Identifier: MIT

use std::ffi::{OsStr, OsString};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Arguments {
    pub words: Vec<OsString>,
    pub json: bool,
    pub help: bool,
    pub version: bool,
}

impl Arguments {
    pub fn parse(input: impl IntoIterator<Item = OsString>) -> Result<Self, &'static str> {
        let mut args = Self::default();
        let mut options = true;
        for word in input {
            match (options, word.to_str()) {
                (true, Some("--")) => options = false,
                (true, Some("--json")) => {
                    if args.json {
                        return Err("--json was specified more than once");
                    }
                    args.json = true;
                }
                (true, Some("-h" | "--help")) => args.help = true,
                (true, Some("--version")) => args.version = true,
                _ => args.words.push(word),
            }
        }
        args.normalize();
        Ok(args)
    }

    fn normalize(&mut self) {
        let command = self.words.first().and_then(|word| word.to_str());
        match command {
            Some("branch" | "brunch") => self.words[0] = "channel".into(),
            Some("diagnostic") => self.words[0] = "diagnostics".into(),
            Some("set") if self.words.get(1).is_some_and(|word| word == "cdc") => {
                self.words.remove(0);
            }
            Some("usb") => {
                if matches!(self.words.as_slice(), [_, request, data, ..] if request == "request" && data == "data") {
                    self.words[1] = "role".into();
                    self.words.remove(2);
                }
            }
            Some("set-slot") if !self.help && !self.version => {
                self.words[0] = "update".into();
                self.words.insert(1, "select-slot".into());
            }
            _ => {}
        }
        if matches!(self.words.as_slice(), [command, channel, ..] if command == "channel" && matches!(channel.to_str(), Some("stable" | "test" | "unstable"))) {
            self.words.insert(1, "set".into());
        }
    }

    pub fn validate_operands(&self) -> Result<(), String> {
        let protected = matches!(
            self.words.first().and_then(|word| word.to_str()),
            Some("channel" | "update" | "sensors" | "test" | "singleboot" | "multiboot")
        );
        if protected {
            for word in self.words.iter().skip(1) {
                if matches!(word.to_str(), Some("--json" | "--help" | "-h" | "--version")) {
                    return Err(format!("unexpected operand after '--': {}", word.to_string_lossy()));
                }
            }
        }
        Ok(())
    }
}

pub fn json_requested(words: &[OsString]) -> bool {
    words
        .iter()
        .take_while(|word| word.as_os_str() != OsStr::new("--"))
        .any(|word| word == "--json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    fn input(words: &[&str]) -> Vec<OsString> {
        words.iter().copied().map(OsString::from).collect()
    }

    #[test]
    fn uses_existing_aliases_and_operands() {
        for (original, expected) in [
            (&["branch", "unstable", "--yes"][..], &["channel", "set", "unstable", "--yes"][..]),
            (&["brunch", "status"], &["channel", "status"]),
            (&["diagnostic", "storage"], &["diagnostics", "storage"]),
            (&["set", "cdc", "off"], &["cdc", "off"]),
            (&["usb", "request", "data", "host"], &["usb", "role", "host"]),
            (&["set-slot", "a"], &["update", "select-slot", "a"]),
        ] {
            assert_eq!(Arguments::parse(input(original)).unwrap().words, input(expected));
        }
        let help = Arguments::parse(input(&["set-slot", "--help"])).unwrap();
        assert!(help.help);
        assert_eq!(help.words, input(&["set-slot"]));
    }

    #[test]
    fn preserves_option_termination_and_raw_operands() {
        let options = input(&["update", "--json", "--", "--help"]);
        assert!(json_requested(&options));
        let parsed = Arguments::parse(options).unwrap();
        assert!(!parsed.help);
        assert_eq!(parsed.words, input(&["update", "--help"]));
        assert_eq!(parsed.validate_operands(), Err("unexpected operand after '--': --help".into()));
        assert!(!json_requested(&input(&["--", "--json"])));
        assert!(Arguments::parse(input(&["--json", "boot", "--json"])).is_err());

        let raw = OsString::from_vec(vec![b'/', b'\xff']);
        let parsed = Arguments::parse(["inventory".into(), raw.clone()]).unwrap();
        assert_eq!(parsed.words[1], raw);
    }
}
