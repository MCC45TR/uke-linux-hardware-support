// SPDX-License-Identifier: GPL-2.0-or-later

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[path = "../../pointer.rs"]
mod pointer;
use pointer::{PointerPosition, ScreenRectangle, project_pointer};

#[cxx::bridge(namespace = "UkeStaticPointer")]
mod ffi {
    struct Output {
        name: String,
        identity: String,
        internal: bool,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    }

    struct Projection {
        moved: bool,
        x: f64,
        y: f64,
    }

    extern "Rust" {
        type Boundary;
        fn new_boundary() -> Box<Boundary>;
        fn acquire(
            self: &mut Boundary,
            owner: &str,
            pid: u32,
            selected_desktop: &str,
            session_active: bool,
            tablet: &str,
            external: &str,
            outputs: &[Output],
        ) -> bool;
        fn owner(self: &Boundary) -> &str;
        fn refresh(self: &mut Boundary, outputs: &[Output]) -> bool;
        fn revoke(self: &mut Boundary) -> bool;
        fn project(self: &Boundary, x: f64, y: f64) -> Projection;
    }
}

const DESKTOP: &str = "/usr/share/applications/org.uke.PlasmaKeyboardRust.desktop";

struct Lease {
    owner: String,
    tablet: String,
    external: String,
    bounds: Vec<ScreenRectangle>,
}

pub struct Boundary(Option<Lease>);

fn new_boundary() -> Box<Boundary> {
    Box::new(Boundary(None))
}

impl Boundary {
    fn acquire(
        &mut self,
        owner: &str,
        pid: u32,
        selected_desktop: &str,
        session_active: bool,
        tablet: &str,
        external: &str,
        outputs: &[ffi::Output],
    ) -> bool {
        if self.0.is_some()
            || !owner.starts_with(':')
            || !session_active
            || selected_desktop != DESKTOP
            || !trusted_provider(pid)
        {
            return false;
        }
        let Some(tablet) = find_output(outputs, tablet, true) else {
            return false;
        };
        let Some(external) = find_output(outputs, external, false) else {
            return false;
        };
        let Some(bounds) = external_bounds(outputs, tablet, external) else {
            return false;
        };
        self.0 = Some(Lease {
            owner: owner.into(),
            tablet: tablet.identity.clone(),
            external: external.identity.clone(),
            bounds,
        });
        true
    }

    fn owner(&self) -> &str {
        self.0.as_ref().map_or("", |lease| lease.owner.as_str())
    }

    fn refresh(&mut self, outputs: &[ffi::Output]) -> bool {
        let Some(lease) = &mut self.0 else {
            return false;
        };
        let Some(tablet) = outputs
            .iter()
            .find(|output| is_internal(output) && output.identity == lease.tablet)
        else {
            return false;
        };
        let Some(external) = outputs
            .iter()
            .find(|output| !is_internal(output) && output.identity == lease.external)
        else {
            return false;
        };
        let Some(bounds) = external_bounds(outputs, tablet, external) else {
            return false;
        };
        lease.bounds = bounds;
        true
    }

    fn revoke(&mut self) -> bool {
        self.0.take().is_some()
    }

    fn project(&self, x: f64, y: f64) -> ffi::Projection {
        self.0
            .as_ref()
            .and_then(|lease| project_pointer(PointerPosition { x, y }, &lease.bounds))
            .map_or(ffi::Projection { moved: false, x, y }, |point| {
                ffi::Projection {
                    moved: true,
                    x: point.x,
                    y: point.y,
                }
            })
    }
}

fn find_output<'a>(
    outputs: &'a [ffi::Output],
    name: &str,
    internal: bool,
) -> Option<&'a ffi::Output> {
    outputs.iter().find(|output| {
        is_internal(output) == internal
            && output.name == name
            && !output.identity.is_empty()
            && output.width > 0
            && output.height > 0
    })
}

fn external_bounds(
    outputs: &[ffi::Output],
    tablet: &ffi::Output,
    external: &ffi::Output,
) -> Option<Vec<ScreenRectangle>> {
    let rectangle = |output: &ffi::Output| ScreenRectangle {
        x: output.x,
        y: output.y,
        width: output.width,
        height: output.height,
    };
    let tablet = rectangle(tablet);
    if tablet.intersects(rectangle(external)) {
        return None;
    }
    Some(
        outputs
            .iter()
            .filter(|output| !is_internal(output))
            .map(rectangle)
            .filter(|output| !tablet.intersects(*output))
            .collect(),
    )
}

fn is_internal(output: &ffi::Output) -> bool {
    #[cfg(feature = "fixture")]
    if fixture_runtime().is_some() && output.name == "Virtual-0" {
        return true;
    }
    output.internal
}

fn provider_executable() -> PathBuf {
    #[cfg(feature = "fixture")]
    if let Some(runtime) = fixture_runtime() {
        return runtime.join("uke-static-test-provider");
    }
    PathBuf::from("/usr/bin/uke-plasma-keyboard-rs")
}

#[cfg(feature = "fixture")]
fn fixture_runtime() -> Option<PathBuf> {
    let directory = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    (std::env::var("UKE_STATIC_POINTER_TEST").as_deref() == Ok("1")
        && directory.join(".uke-static-pointer-fixture").is_file())
    .then_some(directory)
}

fn trusted_provider(pid: u32) -> bool {
    process_matches(pid, std::process::id(), &provider_executable())
}

fn process_matches(pid: u32, parent: u32, executable: &Path) -> bool {
    if pid == 0 || pid == parent {
        return false;
    }
    let process = Path::new("/proc").join(pid.to_string());
    let Ok(status) = fs::read_to_string(process.join("status")) else {
        return false;
    };
    if !status
        .lines()
        .filter_map(|line| line.strip_prefix("PPid:"))
        .any(|value| value.trim().parse() == Ok(parent))
    {
        return false;
    }
    let Ok(expected) = fs::metadata(executable) else {
        return false;
    };
    fs::metadata(process.join("exe"))
        .is_ok_and(|actual| (actual.dev(), actual.ino()) == (expected.dev(), expected.ino()))
}
