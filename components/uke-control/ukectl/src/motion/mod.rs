// SPDX-License-Identifier: MIT

mod broker;
mod iio;
mod journal;
mod ownership;
mod sample;

#[cfg(test)]
mod tests;

pub fn run(arguments: &[std::ffi::OsString]) -> u8 {
    match arguments {
        [] => match broker::serve() {
            Ok(()) => 0,
            Err(_) => {
                eprintln!("Motion service unavailable; posture remains unknown");
                1
            }
        },
        [argument] if argument == "--recover" => u8::from(iio::recover().is_err()),
        _ => {
            eprintln!("Usage: motion [--recover]");
            2
        }
    }
}
