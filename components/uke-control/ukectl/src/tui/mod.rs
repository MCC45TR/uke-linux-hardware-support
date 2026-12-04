// SPDX-License-Identifier: MIT

pub mod display;
mod fixture;
pub mod menu;
mod options;
mod process;
mod receipt;
mod review;
pub mod terminal;
pub mod text;
pub mod touch;

pub use fixture::{Fixture, ResultRecord};
pub use options::{Invocation, Options};
pub use process::{run_terminal, Query};
pub use receipt::Entry;
pub use review::{Access, Effect, Execution, Mode, Parameters, Review};

use crate::actions;
use menu::{Item, Menu};
use serde_json::Value;
use std::ffi::OsString;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    English,
    Turkish,
}

impl Language {
    pub fn choose<'a>(self, en: &'a str, tr: &'a str) -> &'a str {
        match self {
            Self::English => en,
            Self::Turkish => tr,
        }
    }

    pub fn field(self, value: &Value) -> &str {
        value[self.choose("en", "tr")].as_str().unwrap_or("")
    }
}

pub struct Catalog(actions::Catalog);

#[derive(Debug)]
pub struct Start<'a> {
    pub trail: Vec<&'static Menu>,
    pub action: Option<&'a Value>,
    pub topic: Option<&'static str>,
}

impl Catalog {
    pub fn load() -> Result<Self, String> {
        actions::Catalog::load().map(Self)
    }

    pub fn action(&self, id: &str) -> Result<&Value, String> {
        self.0.descriptor(id)
    }

    pub fn items(&self, id: &str) -> Result<Vec<Item<'_>>, String> {
        menu::items(id, self.0.actions()?)
    }

    pub fn start(&self, id: &str) -> Result<Start<'_>, String> {
        if let Ok(target) = menu::menu(menu::legacy(id)) {
            let (action, topic) = match target.diagnostic() {
                Some((name, topic)) => (Some(self.action(name)?), Some(topic)),
                None => (None, None),
            };
            return Ok(Start { trail: menu::trail(target)?, action, topic });
        }
        let action = self.action(id)?;
        Ok(Start { trail: menu::trail(menu::owner(action)?)?, action: Some(action), topic: None })
    }

    pub fn plan(&self, id: &str, values: &[OsString]) -> Result<Value, String> {
        self.0.plan(id, values)
    }

    pub fn review(&self, id: &str, values: &Parameters) -> Result<Review, String> {
        let arguments: Vec<_> = values.iter().map(|(key, value)| format!("{key}={value}").into()).collect();
        self.review_arguments(id, &arguments)
    }

    pub fn review_arguments(&self, id: &str, arguments: &[OsString]) -> Result<Review, String> {
        Review::new(self.plan(id, arguments)?, self.action(id)?)
    }

    pub fn validate_parameter(&self, id: &str, key: &str, value: &str) -> Result<(), String> {
        self.0.validate_parameter(id, key, value)
    }

    pub fn defaults(&self, id: &str) -> Result<Parameters, String> {
        self.action(id)?["parameters"].as_array().ok_or_else(|| "Invalid action parameters".to_owned())?
            .iter().map(|parameter| {
                let key = parameter["id"].as_str().ok_or("Invalid parameter identifier")?;
                let value = parameter["default"].as_str().ok_or("Invalid default parameter")?;
                Ok((key.into(), value.into()))
            }).collect()
    }

    pub fn search(&self, query: &str, language: Language) -> Result<Vec<&Value>, String> {
        fn lower(value: &str) -> String {
            value.chars().map(|letter| letter.to_lowercase().next().unwrap_or(letter)).collect()
        }
        let query = lower(query);
        let words: Vec<_> = query.split_whitespace().collect();
        Ok(self.0.actions()?.iter().filter(|action| {
            let title = &action["title"];
            let mut fields = vec![action["id"].as_str().unwrap_or(""),
                language.field(&action["description"]), Language::English.field(title),
                Language::Turkish.field(title)];
            if let Some(parameters) = action["parameters"].as_array() {
                for parameter in parameters {
                    fields.push(parameter["id"].as_str().unwrap_or(""));
                    fields.push(language.field(&parameter["title"]));
                }
            }
            let label = lower(&fields.join(" "));
            words.iter().all(|word| label.contains(word))
        }).collect())
    }
}
