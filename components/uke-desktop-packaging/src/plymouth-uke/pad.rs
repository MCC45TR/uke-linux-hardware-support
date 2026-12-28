// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    challenge::{Answer, Challenge},
    layout::Rect,
    Ptr,
};
use std::ffi::CString;

unsafe extern "C" {
    fn uke_touch_open(w: i32, h: i32) -> i32;
    fn uke_touch_close(fd: i32);
    fn uke_touch_next(fd: i32, w: i32, h: i32, x: *mut i32, y: *mut i32) -> i32;
    fn uke_pad_clear(v: Ptr);
    fn uke_pad_key(v: Ptr, r: Rect, label: *const std::ffi::c_char, accent: bool) -> bool;
    fn uke_pad_ready(v: Ptr) -> bool;
    fn uke_watch(l: Ptr, fd: i32, p: Ptr) -> Ptr;
    fn ply_event_loop_stop_watching_fd(l: Ptr, watch: Ptr);
}

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Char(char),
    Case,
    Symbols,
    Space,
    Back,
    Exit,
    Enter,
}
use Key::*;
fn keys(w: i32, h: i32, page: u8) -> Vec<(Rect, Key)> {
    let rows = match page {
        1 => ["1234567890", "QWERTYUIOPĞÜ", "ASDFGHJKLŞİ", "ZXCVBNMÖÇI"],
        2 => ["!@#$%^&*()", "-_=+[]{}<>", ";:'\"\\|~`", ",./?€£₺:"],
        _ => ["1234567890", "qwertyuiopğü", "asdfghjklşi", "zxcvbnmöçı"],
    };
    let cw = (w / 13).min(h / 7);
    let ch = (h / 8).min(cw);
    let gap = (ch / 16).max(2);
    let mut keys = vec![];
    let mut put = |x, y, n, k| {
        keys.push((
            Rect {
                x: x + gap,
                y: h - (5 - y) * ch - h / 20 + gap,
                w: cw * n - 2 * gap,
                h: ch - 2 * gap,
            },
            k,
        ))
    };
    for (row, s) in rows.iter().enumerate() {
        let start = (w - cw * s.chars().count() as i32) / 2;
        for (i, c) in s.chars().enumerate() {
            put(start + cw * i as i32, row as i32, 1, Char(c))
        }
    }
    let mut x = (w - 12 * cw) / 2;
    for (k, n) in [
        (Exit, 1),
        (Case, 2),
        (Symbols, 2),
        (Space, 3),
        (Back, 2),
        (Enter, 2),
    ] {
        put(x, 4, n, k);
        x += cw * n;
    }
    keys
}
fn hit(keys: &[(Rect, Key)], x: i32, y: i32) -> Option<Key> {
    keys.iter()
        .find(|(r, _)| x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h)
        .map(|(_, k)| *k)
}
pub struct Pad {
    pub request: Challenge,
    answer: Answer,
    page: u8,
    w: i32,
    h: i32,
    view: Ptr,
    pub fd: i32,
    watch: Ptr,
    event_loop: Ptr,
}
impl Pad {
    pub fn open(
        prompt: &str,
        w: i32,
        h: i32,
        view: Ptr,
        event_loop: Ptr,
        owner: Ptr,
    ) -> Option<Self> {
        if w < 520 || h < 400 || !unsafe { uke_pad_ready(view) } {
            return None;
        }
        let request = Challenge::open(prompt)?;
        let answer = Answer::new()?;
        let fd = unsafe { uke_touch_open(w, h) };
        if fd < 0 {
            return None;
        }
        let s = Self {
            request,
            answer,
            page: 0,
            w,
            h,
            view,
            fd,
            event_loop,
            watch: unsafe { uke_watch(event_loop, fd, owner) },
        };
        (!s.watch.is_null() && s.draw()).then_some(s)
    }
    fn draw(&self) -> bool {
        unsafe { uke_pad_clear(self.view) };
        for (rect, k) in keys(self.w, self.h, self.page) {
            let text = match k {
                Char(c) => c.to_string(),
                Case => if self.page == 1 { "abc" } else { "ABC" }.into(),
                Symbols => if self.page == 2 { "abc" } else { "#+=" }.into(),
                Space => "___".into(),
                Back => "<-".into(),
                Enter => "OK".into(),
                Exit => "×".into(),
            };
            let Ok(label) = CString::new(text) else {
                return false;
            };
            if !unsafe { uke_pad_key(self.view, rect, label.as_ptr(), k == Enter) } {
                return false;
            }
        }
        true
    }
    pub fn disconnected(&mut self) {
        // Plymouth frees the watch itself when a descriptor disconnects.
        self.watch = std::ptr::null_mut();
    }
    pub fn count(&self) -> usize {
        self.answer.count()
    }
    // No frame for intermediate motion or an invalid tap.
    pub fn input(&mut self) -> Option<bool> {
        let mut x = 0;
        let mut y = 0;
        match unsafe { uke_touch_next(self.fd, self.w, self.h, &mut x, &mut y) } {
            0 => return None,
            1 => {}
            _ => return Some(false),
        }
        if !self.request.live() {
            return Some(false);
        }
        let key = hit(&keys(self.w, self.h, self.page), x, y)?;
        Some(self.press(key))
    }
    fn press(&mut self, key: Key) -> bool {
        match key {
            Exit => return false,
            Enter => {
                if self.count() == 0 {
                    return true;
                }
                self.request.reply(&self.answer);
                return false;
            }
            Back => self.answer.pop(),
            Case => {
                self.page = if self.page == 1 { 0 } else { 1 };
                return self.draw();
            }
            Symbols => {
                self.page = if self.page == 2 { 0 } else { 2 };
                return self.draw();
            }
            Space => return self.answer.push(' '),
            Char(c) => return self.answer.push(c),
        }
        true
    }
}
impl Drop for Pad {
    fn drop(&mut self) {
        unsafe {
            if !self.watch.is_null() {
                ply_event_loop_stop_watching_fd(self.event_loop, self.watch)
            }
            uke_touch_close(self.fd);
            uke_pad_clear(self.view);
        }
    }
}
#[test]
fn accessible_keys_and_gaps() {
    for (w, h) in [(3200, 2136), (1068, 1600), (800, 600)] {
        let mut chars = String::new();
        for page in 0..3 {
            let grid = keys(w, h, page);
            assert!(grid.len() <= 56);
            for (r, k) in &grid {
                assert!(r.x >= 0 && r.y > h / 4 && r.x + r.w <= w && r.y + r.h <= h);
                assert!(hit(&grid, r.x + r.w / 2, r.y + r.h / 2) == Some(*k));
                assert!(hit(&grid, r.x - 1, r.y).is_none());
                if let Char(c) = k {
                    chars.push(*c);
                }
            }
        }
        for c in ('!'..='~').chain("ğüşöçıİĞÜŞÖÇ".chars()) {
            assert!(chars.contains(c), "{c}");
        }
    }
}
