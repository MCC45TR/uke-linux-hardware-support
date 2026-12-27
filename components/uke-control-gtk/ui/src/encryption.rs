// SPDX-License-Identifier: MIT
use super::*;
use secret::{Secret, MAX};
use std::{
    cell::Cell,
    ffi::CStr,
    fs,
    io::Write,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    process::{Command, Stdio},
};
const HELPER: &str = "/usr/libexec/uke-control-gtk/root-encryption";
fn action() -> Option<&'static str> {
    let setup = format!("/usr/libexec/senemos-uke/{}/root-setup", system::release()?);
    if unsafe { libc::geteuid() } == 0
        || !Path::new("/dev/uke-hwkm-luks").exists()
        || !tools::executable(HELPER)
        || !tools::executable(&setup)
    {
        return None;
    }
    match fs::metadata("/dev/mapper/uke-root") {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some("encrypt"),
        Ok(m) if m.file_type().is_block_device() && m.rdev() == fs::metadata("/").ok()?.dev() => {
            Some("decrypt")
        }
        _ => None,
    }
}
fn take_password(entry: &gtk::PasswordEntry, decrypt: bool) -> Result<(Secret, usize), &'static str> {
    // Borrow GTK's buffer only until the next edit. Avoid a GString copy.
    let raw = unsafe { CStr::from_ptr(gtk::ffi::gtk_editable_get_text(entry.as_ptr().cast())) }
        .to_bytes();
    let minimum = if decrypt { 6 } else { 12 };
    if !(minimum..=MAX).contains(&raw.len()) {
        return Err(if decrypt {
            "Enter the original recovery password (6 to 4096 bytes)."
        } else {
            "The password must be 12 to 4096 bytes."
        });
    }
    let mut secret = Secret::new().ok_or("Could not protect the password buffer.")?;
    secret.bytes()[..raw.len()].copy_from_slice(raw);
    Ok((secret, raw.len()))
}
fn submit(action: &str, mut secret: Secret, len: usize) -> std::io::Result<bool> {
    let mut child = Command::new("/usr/bin/pkexec")
        .args(["--disable-internal-agent", HELPER, action])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .unwrap()
        .write_all(&secret.bytes()[..len]);
    drop(secret);
    Ok(child.wait()?.success() && sent.is_ok())
}
pub fn append(body: &gtk::Box, owner: &gtk::Widget, pending: Rc<Cell<bool>>) {
    let Some(request) = action() else { return };
    let decrypt = request == "decrypt";
    let button = gtk::Button::with_label(if decrypt {
        "Decrypt Linux disk…"
    } else {
        "Encrypt Linux disk…"
    });
    button.set_halign(gtk::Align::Start);
    body.append(&button);
    let owner = owner.downgrade();
    button.connect_clicked(move|_|{
        let Some(window)=owner.upgrade() else{return};
        if pending.get()||action()!=Some(request){return}
        let warning=if decrypt{"Decryption removes protection at rest. Use the original recovery password."}else{"Use your account password (at least 12 bytes). Keep it for recovery even after changing your login password. The hardware unlocks the disk at boot. An unlocked bootloader limits protection."};
        let dialog=confirmation(if decrypt{"Decrypt Linux disk and restart?"}else{"Encrypt Linux disk and restart?"},&format!("Back up your data first. Both boot slots need compatible kernels. Charge to at least 80% and keep power connected.\n\n{warning}"),if decrypt{"Decrypt and Restart"}else{"Encrypt and Restart"});
        let entry=gtk::PasswordEntry::builder().placeholder_text(if decrypt{"Recovery password"}else{"Account password"}).build();
        dialog.set_extra_child(Some(&entry));
        let owner=owner.clone();let pending=pending.clone();
        dialog.connect_response(None,move|_,response|{
            if response!="apply"||pending.get()||action()!=Some(request){entry.set_text("");return}
            let input=take_password(&entry, decrypt);entry.set_text("");
            let Some(parent)=owner.upgrade() else{return};
            let (password,len)=match input{Ok(v)=>v,Err(e)=>return notice(&parent,"Request unavailable",e)};
            pending.set(true);
            let pending=pending.clone();let owner=owner.clone();
            glib::spawn_future_local(async move{
                let ok=matches!(adw::gio::spawn_blocking(move||submit(request,password,len)).await,Ok(Ok(true)));
                pending.set(false);
                if let Some(parent)=owner.upgrade(){
                    if ok{notice(&parent,"Restart requested","Keep the device connected to power.")}
                    else{notice(&parent,"Encryption request did not complete","Check authorization, the password, power and both boot slots. Check the disk state before trying again.")}
                }
            });
        });
        dialog.present(Some(&window));
    });
}
