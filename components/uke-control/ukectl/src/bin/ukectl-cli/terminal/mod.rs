// SPDX-License-Identifier: MIT

mod app;

use std::ffi::OsString;
use ukectl::tui::{terminal::Terminal, Invocation};

pub(super) fn run(args: &[OsString]) -> u8 {
    let options = match Invocation::parse(args) {
        Ok(Invocation::Version) => {
            println!("uke-control {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        Ok(Invocation::Help) => {
            println!("uke-control tui [--language tr|en] [--read-only] [--no-color] [--start CATEGORY|ACTION] [--fixture FILE]\n\
                      F1 opens help. Arrow keys and touch navigate. Enter opens the selected request.\n\
                      Run as a session user. A fixture displays synthetic results.");
            return 0;
        }
        Ok(Invocation::Session(options)) => options,
        Err(error) => {
            eprintln!("uke-control tui: {}", ukectl::tui::text::sanitize(error.as_bytes()));
            return 64;
        }
    };
    let terminal = match Terminal::open(options.color) {
        Ok(terminal) => terminal,
        Err(error) => {
            eprintln!("uke-control tui: {error}");
            return 1;
        }
    };
    match app::App::new(options, terminal) {
        Ok(mut app) => app.run(),
        Err(error) => {
            eprintln!("uke-control tui: {}", ukectl::tui::text::sanitize(error.as_bytes()));
            1
        }
    }
}
