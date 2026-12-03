// SPDX-License-Identifier: MIT

use super::Language;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Eq, PartialEq)]
pub enum Invocation {
    Help,
    Version,
    Session(Options),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Options {
    pub language: Language,
    pub read_only: bool,
    pub color: bool,
    pub fixture: Option<PathBuf>,
    pub start: String,
}

impl Invocation {
    pub fn parse(args: &[OsString]) -> Result<Self, String> {
        match args {
            [option] if option == "--help" || option == "-h" => return Ok(Self::Help),
            [option] if option == "--version" => return Ok(Self::Version),
            _ => {}
        }
        let mut options = Options {
            language: Language::Turkish,
            read_only: false,
            color: true,
            fixture: None,
            start: "home".into(),
        };
        let mut seen = BTreeSet::new();
        let mut args = args.iter();
        while let Some(argument) = args.next() {
            if !seen.insert(argument) {
                return Err("Duplicate TUI option".into());
            }
            match argument.to_str() {
                Some("--read-only") => options.read_only = true,
                Some("--no-color") => options.color = false,
                Some("--language") => {
                    options.language = match args.next().ok_or("Missing TUI option value")?.to_str() {
                        Some("en") => Language::English,
                        Some("tr") => Language::Turkish,
                        _ => return Err("Language must be tr or en".into()),
                    };
                }
                Some("--start") => {
                    options.start = args.next().ok_or("Missing TUI option value")?
                        .to_str().ok_or("Unknown action identifier")?.into();
                }
                Some("--fixture") => {
                    let path = args.next().ok_or("Missing TUI option value")?;
                    options.fixture = (!path.is_empty()).then(|| PathBuf::from(path));
                }
                _ => return Err(format!("Unknown TUI option: {}", argument.to_string_lossy())),
            }
        }
        Ok(Self::Session(options))
    }
}
