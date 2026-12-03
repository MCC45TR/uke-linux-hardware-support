// SPDX-License-Identifier: MIT

use std::collections::BTreeSet;
use std::ffi::{c_char, c_int, CStr, CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::ptr;

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_get_sessions(sessions: *mut *mut *mut c_char) -> c_int;
    fn sd_seat_get_active(seat: *const c_char, session: *mut *mut c_char, uid: *mut libc::uid_t) -> c_int;
    fn sd_session_get_class(session: *const c_char, class: *mut *mut c_char) -> c_int;
    fn sd_uid_get_sessions(uid: libc::uid_t, require_active: c_int, sessions: *mut *mut *mut c_char) -> c_int;
    fn sd_session_get_uid(session: *const c_char, uid: *mut libc::uid_t) -> c_int;
    fn sd_session_get_type(session: *const c_char, session_type: *mut *mut c_char) -> c_int;
    fn sd_session_is_active(session: *const c_char) -> c_int;
    fn sd_session_is_remote(session: *const c_char) -> c_int;
    fn sd_uid_get_display(uid: libc::uid_t, session: *mut *mut c_char) -> c_int;
    fn sd_session_get_seat(session: *const c_char, seat: *mut *mut c_char) -> c_int;
    fn sd_pid_get_session(pid: libc::pid_t, session: *mut *mut c_char) -> c_int;
    fn sd_bus_path_encode(prefix: *const c_char, external_id: *const c_char, path: *mut *mut c_char) -> c_int;
}

pub(crate) fn foreground_graphical_user() -> bool {
    let mut session = ptr::null_mut();
    let mut class = ptr::null_mut();
    // Each successful sd-login getter supplies its own allocated string.
    unsafe {
        let graphical = sd_seat_get_active(c"seat0".as_ptr(), &mut session, ptr::null_mut()) >= 0 && !session.is_null()
            && sd_session_get_class(session, &mut class) >= 0 && !class.is_null()
            && CStr::from_ptr(class) == c"user" && has_type(session, true);
        libc::free(class.cast());
        libc::free(session.cast());
        graphical
    }
}

pub(crate) fn active_local_display(uid: libc::uid_t) -> bool {
    if uid == 0 { return false; }
    let mut display = ptr::null_mut();
    let mut seat = ptr::null_mut();
    let mut owner = 0;
    // Successful getters return allocated C strings, released before returning.
    unsafe {
        let admitted = sd_uid_get_display(uid, &mut display) >= 0 && !display.is_null()
            && *display != 0 && sd_session_get_uid(display, &mut owner) >= 0 && owner == uid
            && sd_session_is_active(display) > 0 && sd_session_is_remote(display) == 0
            && sd_session_get_seat(display, &mut seat) >= 0 && !seat.is_null() && *seat != 0;
        libc::free(seat.cast());
        libc::free(display.cast());
        admitted
    }
}

struct Sessions {
    names: *mut *mut c_char,
    count: usize,
}

impl Sessions {
    fn list(uid: Option<libc::uid_t>) -> Self {
        let mut names = ptr::null_mut();
        let count = unsafe {
            if let Some(uid) = uid { sd_uid_get_sessions(uid, 0, &mut names) } else { sd_get_sessions(&mut names) }
        };
        Self { names, count: usize::try_from(count).unwrap_or_default() }
    }

    fn names(&self) -> &[*mut c_char] {
        if self.names.is_null() || self.count == 0 { return &[]; }
        // libsystemd assigns an owned array containing count allocated strings.
        unsafe { std::slice::from_raw_parts(self.names, self.count) }
    }
}

impl Drop for Sessions {
    fn drop(&mut self) {
        for &name in self.names() { unsafe { libc::free(name.cast()); } }
        unsafe { libc::free(self.names.cast()); }
    }
}

fn has_type(name: *const c_char, include_x11: bool) -> bool {
    let mut session_type = ptr::null_mut();
    let code = unsafe { sd_session_get_type(name, &mut session_type) };
    let matches = code >= 0 && !session_type.is_null() && {
        let kind = unsafe { CStr::from_ptr(session_type) }.to_bytes();
        kind == b"wayland" || (include_x11 && kind == b"x11")
    };
    unsafe { libc::free(session_type.cast()); }
    matches
}

pub fn graphical_uid() -> Option<libc::uid_t> {
    let sessions = Sessions::list(None);
    if sessions.count > 256 { return None; }
    let mut users = BTreeSet::new();
    for &name in sessions.names() {
        let mut uid = 0;
        if !name.is_null() && unsafe { sd_session_is_active(name) } > 0 && has_type(name, true)
            && unsafe { sd_session_get_uid(name, &mut uid) } >= 0 && uid != 0
        {
            users.insert(uid);
        }
    }
    if users.len() == 1 { users.first().copied() } else { None }
}

pub(crate) fn active_wayland_seat_user() -> Option<(CString, libc::uid_t)> {
    active_seat_user(false)
}

pub(crate) fn active_graphical_seat_path() -> Option<CString> {
    let (session, _) = active_graphical_seat_user()?;
    logind_session_path(&session)
}

pub(crate) fn active_graphical_seat_user() -> Option<(CString, libc::uid_t)> {
    active_seat_user(true)
}

fn logind_session_path(session: &CStr) -> Option<CString> {
    let mut path = ptr::null_mut();
    let encoded = unsafe {
        sd_bus_path_encode(c"/org/freedesktop/login1/session".as_ptr(), session.as_ptr(), &mut path) >= 0
    };
    let result = (encoded && !path.is_null()).then(|| unsafe { CStr::from_ptr(path).to_owned() });
    unsafe { libc::free(path.cast()); }
    result
}

fn active_seat_user(include_x11: bool) -> Option<(CString, libc::uid_t)> {
    let (mut session, mut class, mut uid) = (ptr::null_mut(), ptr::null_mut(), 0);
    // The two login APIs return owned strings. Only select a real user on the primary seat.
    unsafe {
        let active = sd_seat_get_active(c"seat0".as_ptr(), &mut session, &mut uid) >= 0
            && !session.is_null() && uid != 0
            && sd_session_get_class(session, &mut class) >= 0 && !class.is_null()
            && CStr::from_ptr(class) == c"user"
            && local_graphical(CStr::from_ptr(session), uid, include_x11);
        let result = active.then(|| (CStr::from_ptr(session).to_owned(), uid));
        libc::free(class.cast());
        libc::free(session.cast());
        result
    }
}

pub fn active_local_wayland_session() -> bool {
    let uid = unsafe { libc::getuid() };
    if uid == 0 || unsafe { libc::geteuid() } != uid { return false; }
    let sessions = Sessions::list(Some(uid));
    if sessions.count > 256 { return false; }
    sessions.names().iter().copied().filter(|&name| !name.is_null()
        && unsafe { sd_session_is_active(name) } > 0 && unsafe { sd_session_is_remote(name) } == 0
        && has_type(name, false)).count() == 1
}

pub(crate) fn active_local_wayland_display() -> bool {
    let uid = unsafe { libc::getuid() };
    if uid == 0 || unsafe { libc::geteuid() } != uid {
        return false;
    }
    let mut display = ptr::null_mut();
    // logind returns an owned string on success.
    let active = unsafe {
        sd_uid_get_display(uid, &mut display) >= 0 && !display.is_null()
            && sd_session_is_active(display) > 0 && sd_session_is_remote(display) == 0
    } && has_type(display, false);
    unsafe { libc::free(display.cast()); }
    active
}

pub(crate) struct WaylandSession {
    name: CString,
    uid: libc::uid_t,
}

impl WaylandSession {
    pub(crate) fn resolve(inherited: Option<&OsStr>) -> Option<Self> {
        let uid = unsafe { libc::getuid() };
        let mut name = ptr::null_mut();
        // The returned session identifier is owned by the caller.
        let identified = unsafe { sd_pid_get_session(0, &mut name) } >= 0 && !name.is_null();
        let pid_session = identified.then(|| unsafe { CStr::from_ptr(name).to_owned() });
        unsafe { libc::free(name.cast()); }
        let name = select_wayland_session(pid_session, inherited, || {
            let sessions = Sessions::list(Some(uid));
            if sessions.count > 256 { return None; }
            let mut matching = sessions.names().iter().copied()
                .filter(|name| !name.is_null())
                .map(|name| unsafe { CStr::from_ptr(name) })
                .filter(|name| local_wayland(name, uid));
            let first = matching.next()?;
            matching.next().is_none().then(|| first.to_owned())
        })?;
        Some(Self { name, uid })
    }

    pub(crate) fn active(&self) -> bool {
        local_wayland(&self.name, self.uid)
            && unsafe { sd_session_is_active(self.name.as_ptr()) } == 1
    }
}

fn select_wayland_session(
    pid_session: Option<CString>,
    inherited: Option<&OsStr>,
    discover: impl FnOnce() -> Option<CString>,
) -> Option<CString> {
    if let Some(session) = pid_session { return Some(session); }
    if let Some(session) = inherited { return CString::new(session.as_bytes()).ok(); }
    discover()
}

fn local_wayland(name: &CStr, uid: libc::uid_t) -> bool {
    local_graphical(name, uid, false)
}

fn local_graphical(name: &CStr, uid: libc::uid_t, include_x11: bool) -> bool {
    if name.is_empty() { return false; }
    let mut owner = 0;
    (unsafe { sd_session_get_uid(name.as_ptr(), &mut owner) }) >= 0
        && owner == uid && unsafe { sd_session_is_remote(name.as_ptr()) } == 0
        && has_type(name.as_ptr(), include_x11)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logind_session_path_escapes_numeric_and_punctuated_ids() {
        assert_eq!(logind_session_path(c"1").as_deref(), Some(c"/org/freedesktop/login1/session/_31"));
        assert_eq!(logind_session_path(c"c2").as_deref(), Some(c"/org/freedesktop/login1/session/c2"));
        assert_eq!(logind_session_path(c"c_3").as_deref(), Some(c"/org/freedesktop/login1/session/c_5f3"));
    }

    #[test]
    fn uses_pid_then_explicit_session_before_discovering_a_unique_session() {
        let no_discovery = || panic!("explicit session must prevent enumeration");
        assert_eq!(select_wayland_session(Some(c"pid".to_owned()), Some(OsStr::new("env")), no_discovery).as_deref(), Some(c"pid"));
        assert_eq!(select_wayland_session(None, Some(OsStr::new("env")), no_discovery).as_deref(), Some(c"env"));
        assert_eq!(select_wayland_session(None, Some(OsStr::new("")), no_discovery).as_deref(), Some(c""));
        assert_eq!(select_wayland_session(None, None, || Some(c"unique".to_owned())).as_deref(), Some(c"unique"));
        assert!(select_wayland_session(None, None, || None).is_none());
    }
}
