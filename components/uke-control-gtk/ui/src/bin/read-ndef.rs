// SPDX-License-Identifier: MIT
use adw::glib::Unichar;
use adw::{gio, glib, prelude::*};
use std::{cell::Cell, process::ExitCode, rc::Rc, time::Duration};
fn proxy(object: &gio::DBusObject, interface: &str) -> Option<gio::DBusProxy> {
    gio::prelude::DBusObjectExt::interface(object, interface)?
        .downcast()
        .ok()
}
fn active(adapter: &gio::DBusProxy, name: &str) -> bool {
    adapter
        .cached_property(name)
        .and_then(|v| v.get())
        .unwrap_or(false)
}
fn show(record: &gio::DBusProxy) -> bool {
    let mut any = false;
    for key in ["Type", "Language", "Representation", "URI", "MIMEType"] {
        if let Some(value) = record
            .cached_property(key)
            .and_then(|v| v.get::<String>())
            .filter(|s| s.len() <= 4096)
        {
            let safe: String = value
                .chars()
                .filter(|c| !c.is_control() && c.unicode_type() != glib::UnicodeType::Format)
                .collect();
            println!("{key}   {safe}");
            any = true;
        }
    }
    any
}
fn scan() -> Result<bool, &'static str> {
    // Block before GIO starts its worker threads. A waiter asks the loop to finish the scan.
    let signals = unsafe {
        let mut mask = std::mem::zeroed();
        libc::sigemptyset(&mut mask);
        libc::sigaddset(&mut mask, libc::SIGTERM);
        libc::sigaddset(&mut mask, libc::SIGINT);
        if libc::pthread_sigmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()) != 0 {
            return Err("Cannot monitor cancellation.");
        }
        mask
    };
    let manager = gio::DBusObjectManagerClient::for_bus_sync(
        gio::BusType::System,
        gio::DBusObjectManagerClientFlags::DO_NOT_AUTO_START,
        "org.neard",
        "/",
        gio::Cancellable::NONE,
    )
    .map_err(|_| "Start the NFC reader service first.")?;
    let adapter = manager
        .objects()
        .iter()
        .filter_map(|o| proxy(o, "org.neard.Adapter"))
        .find(|a| active(a, "Powered") && !active(a, "Polling"))
        .ok_or("No idle, powered NFC reader. Connect a supported USB reader.")?;
    let prefix = format!("{}/", adapter.object_path());
    let found = Rc::new(Cell::new(false));
    let event = glib::MainLoop::new(None, false);
    let done = found.clone();
    let finish = event.clone();
    manager.connect_object_added(move |_, object| {
        if object.object_path().starts_with(&prefix)
            && proxy(object, "org.neard.Record").as_ref().is_some_and(show)
            && !done.replace(true)
        {
            let event = finish.clone();
            glib::timeout_add_local_once(Duration::from_millis(300), move || event.quit());
        }
    });
    let stop = event.clone();
    std::thread::spawn(move || {
        let mut signal = 0;
        if unsafe { libc::sigwait(&signals, &mut signal) } == 0 {
            stop.quit()
        }
    });
    let call = |name: &str, args: Option<&glib::Variant>| {
        adapter.call_sync(
            name,
            args,
            gio::DBusCallFlags::NO_AUTO_START,
            2500,
            gio::Cancellable::NONE,
        )
    };
    call("StartPollLoop", Some(&("Initiator",).to_variant()))
        .map_err(|_| "Reader refused the scan. Check permissions.")?;
    let finish = event.clone();
    glib::timeout_add_local_once(Duration::from_secs(30), move || finish.quit());
    event.run();
    if active(&adapter, "Polling") {
        let _ = call("StopPollLoop", None);
    }
    Ok(found.get())
}
fn main() -> ExitCode {
    match scan() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("Scan ended without an NDEF record.");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{e}");
            69.into()
        }
    }
}
