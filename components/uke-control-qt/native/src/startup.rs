// SPDX-License-Identifier: MIT

use std::ffi::{c_char, c_void, CStr, CString, OsStr};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

#[derive(Debug, Default)]
struct Options<'a> {
    fixture: Option<&'a CStr>,
    action: Option<&'a CStr>,
    topic: Option<&'a CStr>,
    read_only: bool,
    overlay: bool,
    appearance: bool,
    waydroid: bool,
    help: bool,
    help_all: bool,
    version: bool,
}

#[derive(Clone, Copy)]
enum Flag {
    Fixture, Start, Topic, ReadOnly, Overlay, Appearance, Waydroid, Help, HelpAll, Version,
}

const OPTIONS: [(Flag, &CStr, &CStr, &CStr); 7] = [
    (Flag::Fixture, c"fixture", c"file", c"Run without any commands, using a bounded simulation fixture."),
    (Flag::ReadOnly, c"read-only", c"", c"Disable mutations and local file creation."),
    (Flag::Start, c"start", c"action-id", c"Open a known action guide without executing it."),
    (Flag::Topic, c"topic", c"topic-id", c"Open a settings page."),
    (Flag::Appearance, c"appearance-info", c"", c"Print actual Qt/KDE appearance metadata without opening a window or querying devices."),
    (Flag::Waydroid, c"waydroid", c"", c"Open the Waydroid installer without starting installation."),
    (Flag::Overlay, c"display-overlay", c"", c"Run the composited display timing overlay"),
];

impl<'a> Options<'a> {
    fn set(&mut self, flag: Flag, value: Option<&'a CStr>) {
        match flag {
            Flag::Fixture => self.fixture = value,
            Flag::Start => self.action = value,
            Flag::Topic => self.topic = value,
            Flag::ReadOnly => self.read_only = true,
            Flag::Overlay => self.overlay = true,
            Flag::Appearance => self.appearance = true,
            Flag::Waydroid => self.waydroid = true,
            Flag::Help => self.help = true,
            Flag::HelpAll => self.help_all = true,
            Flag::Version => self.version = true,
        }
    }
}

fn long_flag(name: &[u8]) -> Option<(Flag, bool)> {
    match name {
        b"help" => Some((Flag::Help, false)),
        b"help-all" => Some((Flag::HelpAll, false)),
        b"version" => Some((Flag::Version, false)),
        _ => OPTIONS.iter().find_map(|&(flag, candidate, value, _)| {
            (name == candidate.to_bytes()).then_some((flag, !value.is_empty()))
        }),
    }
}

fn options<'a>(mut args: impl Iterator<Item = &'a CStr>) -> Result<Options<'a>, String> {
    let mut result = Options::default();
    let mut error = None;
    let mut unknown = Vec::new();
    while let Some(arg) = args.next() {
        let bytes = arg.to_bytes();
        if bytes == b"--" {
            break;
        }
        if let Some(long) = bytes.strip_prefix(b"--") {
            let delimiter = long.iter().position(|&byte| byte == b'=');
            let name = &long[..delimiter.unwrap_or(long.len())];
            let Some((flag, takes_value)) = long_flag(name) else {
                unknown.push(String::from_utf8_lossy(name).into_owned());
                continue;
            };
            if takes_value {
                // For the equals form the substring shares the original argv's final NUL.
                let value = match delimiter {
                    Some(index) => CStr::from_bytes_with_nul(&arg.to_bytes_with_nul()[index + 3..]).ok(),
                    None => args.next(),
                };
                if value.is_none() {
                    error = Some(format!("Missing value after '{}'.", arg.to_string_lossy()));
                    break;
                }
                result.set(flag, value);
            } else if delimiter.is_some() {
                error = Some(format!("Unexpected value after '--{}'.", String::from_utf8_lossy(name)));
            } else {
                result.set(flag, None);
            }
        } else if bytes.starts_with(b"-") && bytes.len() > 1 {
            let group = String::from_utf8_lossy(&bytes[1..]);
            let mut letters = group.chars().peekable();
            while let Some(letter) = letters.next() {
                let flag = match letter {
                    'h' => Flag::Help,
                    'v' => Flag::Version,
                    _ => {
                        unknown.push(letter.to_string());
                        continue;
                    }
                };
                if letters.peek() == Some(&'=') {
                    let short = &bytes[..bytes.iter().position(|&byte| byte == b'=').unwrap_or(bytes.len())];
                    error = Some(format!("Unexpected value after '{}'.", String::from_utf8_lossy(short)));
                    break;
                }
                result.set(flag, None);
            }
        }
    }
    if let Some(error) = error {
        return Err(error);
    }
    match unknown.as_slice() {
        [] => Ok(result),
        [name] => Err(format!("Unknown option '{name}'.")),
        _ => Err(format!("Unknown options: {}.", unknown.join(", "))),
    }
}

#[repr(C)]
pub struct HelpOption {
    name: *const c_char,
    value: *const c_char,
    description: *const c_char,
}

#[repr(C)]
pub struct QtApplication {
    overlay: unsafe extern "C" fn() -> i32,
    appearance: unsafe extern "C" fn(*mut c_void) -> i32,
    open: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_char,
        *const c_char,
        bool,
        bool,
    ) -> i32,
    error: unsafe extern "C" fn(*const c_char),
    help: unsafe extern "C" fn(*const c_char, *const HelpOption, usize, bool) -> i32,
}

#[derive(Debug, Eq, PartialEq)]
enum Mode {
    Overlay,
    Appearance,
    Desktop,
    RefuseRoot,
}

fn mode(overlay: bool, appearance: bool, fixture: bool, privileged: bool) -> Mode {
    if overlay {
        Mode::Overlay
    } else if appearance {
        Mode::Appearance
    } else if privileged && !fixture {
        Mode::RefuseRoot
    } else {
        Mode::Desktop
    }
}

fn report(application: &QtApplication, error: String) {
    if let Ok(message) = CString::new(error.replace('\0', "\\0")) {
        unsafe { (application.error)(message.as_ptr()) };
    }
}

/// # Safety
/// Qt owns argv (with argc readable NUL-terminated argument pointers) and the
/// application for the duration of the call. Qt has removed its own options.
/// Callbacks consume borrowed inputs synchronously and never unwind into Rust.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_run(
    argc: i32,
    argv: *const *const c_char,
    application: *const QtApplication,
    context: *mut c_void,
) -> i32 {
    let Some(application) = (unsafe { application.as_ref() }) else {
        return 64;
    };
    if argc <= 0 || argv.is_null() {
        return 64;
    }
    let argv = unsafe { std::slice::from_raw_parts(argv, argc as usize) };
    if argv.iter().any(|arg| arg.is_null()) {
        return 64;
    }
    let options = match options(argv[1..].iter().map(|&arg| unsafe { CStr::from_ptr(arg) })) {
        Ok(options) => options,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "uke-control-qt: {error}");
            return 1;
        }
    };
    if options.version {
        let _ = writeln!(io::stdout().lock(), "uke-control-qt {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if options.help || options.help_all {
        let list = OPTIONS.map(|(_, name, value, description)| HelpOption {
            name: name.as_ptr(), value: value.as_ptr(), description: description.as_ptr(),
        });
        let description = c"Native Kirigami interface to the Uke Control client. Run as a normal session user.";
        return unsafe { (application.help)(description.as_ptr(), list.as_ptr(), list.len(), !options.help) };
    }
    let fixture = options.fixture.is_some();
    match mode(options.overlay, options.appearance, fixture, unsafe { libc::geteuid() } == 0) {
        Mode::Overlay => return unsafe { (application.overlay)() },
        Mode::Appearance => return unsafe { (application.appearance)(context) },
        Mode::RefuseRoot => {
            report(application, "Run Uke Control as a normal graphical session user; root GUI is refused.".into());
            return 77;
        }
        Mode::Desktop => {}
    }
    let document = if let Some(fixture) = options.fixture {
        let path = Path::new(OsStr::from_bytes(fixture.to_bytes()));
        match crate::client::fixture_document(path)
            .and_then(|document| CString::new(document.to_string()).map_err(|_| "Invalid fixture document".into()))
        {
            Ok(document) => Some(document),
            Err(error) => {
                report(application, error);
                return 64;
            }
        }
    } else {
        None
    };
    let document = document.as_ref().map_or(ptr::null(), |value| value.as_ptr());
    let action = options.action.map_or(ptr::null(), CStr::as_ptr);
    let topic = options.topic.map_or(ptr::null(), CStr::as_ptr);
    unsafe {
        (application.open)(context, document, action, topic, options.read_only, options.waydroid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_qt_cli_values_compact_flags_and_option_terminator() {
        let request = options([
            c"unused", c"--fixture=first", c"--read-only", c"--start", c"--",
            c"--fixture", c"\xff", c"--topic=display=internal", c"-hv", c"--help-all",
            c"--", c"--unknown",
        ].into_iter()).unwrap();
        assert_eq!(request.fixture.unwrap().to_bytes(), b"\xff");
        assert_eq!(request.action, Some(c"--"));
        assert_eq!(request.topic, Some(c"display=internal"));
        assert!(request.read_only && request.help && request.version && request.help_all);
        assert!(!request.appearance);
    }

    #[test]
    fn reports_invalid_options_before_help_or_version_can_take_effect() {
        assert_eq!(options([c"--version", c"--unknown"].into_iter()).unwrap_err(), "Unknown option 'unknown'.");
        assert_eq!(options([c"--unknown", c"--topic"].into_iter()).unwrap_err(), "Missing value after '--topic'.");
        assert_eq!(options([c"-vh=yes"].into_iter()).unwrap_err(), "Unexpected value after '-vh'.");
        assert_eq!(options([c"--read-only=no"].into_iter()).unwrap_err(), "Unexpected value after '--read-only'.");
        assert_eq!(options([c"--topic="].into_iter()).unwrap().topic, Some(c""));
    }

    #[test]
    fn root_requires_an_explicit_fixture_for_the_settings_window() {
        assert_eq!(mode(false, false, false, true), Mode::RefuseRoot);
        assert_eq!(mode(false, false, true, true), Mode::Desktop);
        assert_eq!(mode(false, false, false, false), Mode::Desktop);
        assert_eq!(mode(false, true, false, true), Mode::Appearance);
        assert_eq!(mode(true, true, false, false), Mode::Overlay);
    }
}
