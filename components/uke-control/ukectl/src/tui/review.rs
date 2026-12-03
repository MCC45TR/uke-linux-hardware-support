// SPDX-License-Identifier: MIT

use super::{Language, Options};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

pub type Parameters = BTreeMap<String, String>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Live,
    ReadOnly,
    Fixture,
}

impl Mode {
    pub fn session(options: &Options) -> Self {
        if options.fixture.is_some() {
            Self::Fixture
        } else if options.read_only {
            Self::ReadOnly
        } else {
            Self::Live
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    User,
    ActiveSession,
    Root,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    Read,
    LocalFile,
    Device,
    Packages,
    Maintenance,
    Publish,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Execution {
    Synthetic,
    Capture,
    Terminal,
}

#[derive(Clone, Copy, Debug)]
enum Presentation {
    Capture(Duration),
    Terminal,
}

#[derive(Clone, Debug)]
pub struct Review {
    action_id: String,
    values: Parameters,
    argv: Vec<String>,
    effect: Effect,
    access: Access,
    presentation: Presentation,
}

impl Review {
    pub(super) fn new(plan: Value, action: &Value) -> Result<Self, String> {
        let text = |value: &Value| value.as_str().map(str::to_owned).ok_or("Invalid action plan text");
        let action_id = text(&plan["action_id"])?;
        let values = plan["parameters"].as_object().ok_or("Invalid action parameters")?
            .iter().map(|(key, value)| text(value).map(|value| (key.clone(), value)))
            .collect::<Result<_, _>>()?;
        let argv = plan["argv"].as_array().ok_or("Invalid action arguments")?
            .iter().map(text).collect::<Result<_, _>>()?;
        let effect = match plan["effect"].as_str() {
            Some("read") => Effect::Read,
            Some("local_file") => Effect::LocalFile,
            Some("device") => Effect::Device,
            Some("packages") => Effect::Packages,
            Some("maintenance") => Effect::Maintenance,
            Some("publish") => Effect::Publish,
            _ => return Err("Unknown action effect".into()),
        };
        let access = match plan["access"].as_str() {
            Some("user") => Access::User,
            Some("active_local_session") => Access::ActiveSession,
            Some("root") => Access::Root,
            _ => return Err("Unknown action access".into()),
        };
        let presentation = match plan["terminal_required"].as_bool() {
            Some(true) => Presentation::Terminal,
            Some(false) if effect == Effect::Read && access != Access::Root => {
                let seconds = action["query_timeout_seconds"].as_u64().ok_or("Invalid query timeout")?;
                Presentation::Capture(Duration::from_secs(seconds))
            }
            Some(false) => return Err("Only reads without terminal authentication can be captured".into()),
            None => return Err("Invalid action presentation".into()),
        };
        Ok(Self { action_id, values, argv, effect, access, presentation })
    }

    pub fn action_id(&self) -> &str { &self.action_id }
    pub fn values(&self) -> &Parameters { &self.values }
    pub fn arguments(&self) -> &[String] { &self.argv }
    pub fn effect(&self) -> Effect { self.effect }
    pub fn access(&self) -> Access { self.access }
    pub fn capture_timeout(&self) -> Option<Duration> {
        match self.presentation {
            Presentation::Capture(timeout) => Some(timeout),
            Presentation::Terminal => None,
        }
    }

    pub fn confirmation(&self, language: Language) -> &str {
        match self.effect {
            Effect::Maintenance => &self.action_id,
            Effect::Publish => self.values.get("repository").map_or("", String::as_str),
            Effect::Packages if language == Language::Turkish => "UYGULA",
            Effect::Packages => "APPLY",
            _ => "",
        }
    }

    pub fn admit(&self, mode: Mode, language: Language, phrase: &str, approved: bool) -> Result<Execution, String> {
        if self.effect != Effect::Read {
            if mode != Mode::Live {
                return Err("Changes are disabled in this mode.".into());
            }
            if !approved || phrase != self.confirmation(language) {
                return Err("Confirmation does not match. Nothing ran.".into());
            }
        }
        Ok(if mode == Mode::Fixture {
            Execution::Synthetic
        } else if matches!(self.presentation, Presentation::Terminal) {
            Execution::Terminal
        } else {
            Execution::Capture
        })
    }
}
