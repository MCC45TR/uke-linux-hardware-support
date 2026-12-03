// SPDX-License-Identifier: MIT

use std::env;
use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;
use ukectl::tui::{run_terminal, text, Catalog, Language, Mode, Review};

fn review(catalog: &Catalog, words: &[OsString]) -> Result<Review, String> {
    let action = words.first().filter(|_| words.len() <= 33)
        .ok_or("Select one catalog action with bounded typed parameters.")?;
    let action = action.to_str().ok_or("Unknown action identifier")?;
    let request = catalog.review_arguments(action, &words[1..]).map_err(|message| {
        if message == "parameters must be distinct KEY=VALUE arguments" {
            "Parameters must be distinct KEY=VALUE arguments.".into()
        } else {
            message
        }
    })?;
    if request.capture_timeout().is_some() {
        return Err("Use the read-only query interface for captured observations.".into());
    }
    Ok(request)
}

struct IgnoreSignal(libc::c_int, libc::sighandler_t);

impl IgnoreSignal {
    fn new(signal: libc::c_int) -> Result<Self, String> {
        let previous = unsafe { libc::signal(signal, libc::SIG_IGN) };
        if previous == libc::SIG_ERR {
            return Err("Cannot preserve terminal interrupt handling.".into());
        }
        Ok(Self(signal, previous))
    }
}

impl Drop for IgnoreSignal {
    fn drop(&mut self) {
        unsafe { libc::signal(self.0, self.1); }
    }
}

fn execute(request: &Review, title: &str) -> Result<u8, String> {
    println!("\n{title}\n{}\n\nExisting authentication and backend confirmations still apply.",
        text::command_arguments(request.arguments()));
    io::stdout().flush().map_err(|error| format!("Cannot display the reviewed request: {error}"))?;
    let language = Language::English;
    // The ordinary-user GUI has already reviewed this request. The backend
    // still owns authentication, hardware admission and its confirmations.
    let result = {
        let _interrupt = IgnoreSignal::new(libc::SIGINT)?;
        let _quit = IgnoreSignal::new(libc::SIGQUIT)?;
        run_terminal(request, Mode::Live, language, request.confirmation(language), true)?
    };
    if !result.error.is_empty() {
        return Err(text::sanitize(&result.error));
    }
    let summary = if result.status == 0 { "Command completed." } else { "Command did not complete." };
    println!("\n{summary} Exit status: {}\nInspect current device state before making another request.", result.status);
    Ok(u8::try_from(result.status).unwrap_or(125))
}

fn refuse(message: &str, status: u8) -> ExitCode {
    eprintln!("Uke Control: {}", text::sanitize(message.as_bytes()));
    ExitCode::from(status)
}

fn main() -> ExitCode {
    let words: Vec<_> = env::args_os().skip(1).collect();
    if matches!(words.as_slice(), [option] if option == "--help") {
        println!("Uke Control graphical terminal companion\nUsage: frontend-request ACTION_ID [KEY=VALUE ...]\nRevalidates a catalog action; existing authentication and backend approvals apply.");
        return ExitCode::SUCCESS;
    }
    let catalog = match Catalog::load() {
        Ok(catalog) => catalog,
        Err(error) => return refuse(&error, 1),
    };
    let request = match review(&catalog, &words) {
        Ok(request) => request,
        Err(error) => return refuse(&error, 64),
    };
    if unsafe { libc::geteuid() } == 0 {
        return refuse("Run Uke Control as your normal session user; authentication applies only to the selected backend action.", 1);
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return refuse("This request requires an interactive terminal.", 1);
    }
    let title = match catalog.action(request.action_id()) {
        Ok(action) => Language::English.field(&action["title"]),
        Err(error) => return refuse(&error, 1),
    };
    let result = match execute(&request, title) {
        Ok(status) => ExitCode::from(status),
        Err(error) => refuse(&error, 1),
    };
    print!("Press Enter to close this terminal.");
    let _ = io::stdout().flush();
    let _ = io::stdin().read_line(&mut String::new());
    result
}
