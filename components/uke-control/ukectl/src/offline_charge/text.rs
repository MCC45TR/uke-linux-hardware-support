// SPDX-License-Identifier: MIT

use std::ffi::{c_void, CString};
use std::marker::PhantomData;
use std::ptr::{self, NonNull};

const PANGO_SCALE: f64 = 1024.0;
// Cairo's native RGB24 format uses one u32 per pixel, with padding above RRGGBB.
const CAIRO_FORMAT_RGB24: libc::c_int = 1;

#[link(name = "cairo")]
extern "C" {
    fn cairo_image_surface_create_for_data(data: *mut u8, format: libc::c_int, width: i32, height: i32, stride: i32) -> *mut c_void;
    fn cairo_surface_status(surface: *mut c_void) -> libc::c_int;
    fn cairo_surface_flush(surface: *mut c_void);
    fn cairo_surface_destroy(surface: *mut c_void);
    fn cairo_create(surface: *mut c_void) -> *mut c_void;
    fn cairo_status(context: *mut c_void) -> libc::c_int;
    fn cairo_destroy(context: *mut c_void);
    fn cairo_set_source_rgb(context: *mut c_void, red: f64, green: f64, blue: f64);
    fn cairo_move_to(context: *mut c_void, x: f64, y: f64);
}

#[link(name = "pangocairo-1.0")]
extern "C" {
    fn pango_cairo_create_layout(context: *mut c_void) -> *mut c_void;
    fn pango_cairo_show_layout(context: *mut c_void, layout: *mut c_void);
}

#[link(name = "pango-1.0")]
extern "C" {
    fn pango_layout_set_text(layout: *mut c_void, text: *const libc::c_char, length: libc::c_int);
    fn pango_layout_set_font_description(layout: *mut c_void, description: *const c_void);
    fn pango_layout_get_pixel_size(layout: *mut c_void, width: *mut i32, height: *mut i32);
    fn pango_layout_get_context(layout: *mut c_void) -> *mut c_void;
    fn pango_layout_context_changed(layout: *mut c_void);
    fn pango_language_from_string(language: *const libc::c_char) -> *mut c_void;
    fn pango_context_set_language(context: *mut c_void, language: *mut c_void);
    fn pango_font_description_from_string(name: *const libc::c_char) -> *mut c_void;
    fn pango_font_description_set_absolute_size(description: *mut c_void, size: f64);
    fn pango_font_description_free(description: *mut c_void);
}

#[link(name = "gobject-2.0")]
extern "C" {
    fn g_object_unref(object: *mut c_void);
}

pub(super) struct Text<'a> {
    surface: *mut c_void,
    context: *mut c_void,
    layout: *mut c_void,
    font: *mut c_void,
    pixels: PhantomData<&'a mut [u32]>,
}

impl<'a> Text<'a> {
    pub(super) fn new(pixels: &'a mut [u32], width: i32, height: i32, language: Option<&str>) -> Option<Self> {
        let stride = width.checked_mul(4)?;
        if width <= 0 || height <= 0 || pixels.len() != width as usize * height as usize {
            return None;
        }
        let mut text = Self {
            surface: unsafe { cairo_image_surface_create_for_data(pixels.as_mut_ptr().cast(), CAIRO_FORMAT_RGB24, width, height, stride) },
            context: ptr::null_mut(),
            layout: ptr::null_mut(),
            font: ptr::null_mut(),
            pixels: PhantomData,
        };
        NonNull::new(text.surface)?;
        if unsafe { cairo_surface_status(text.surface) } != 0 {
            return None;
        }
        text.context = unsafe { cairo_create(text.surface) };
        NonNull::new(text.context)?;
        if unsafe { cairo_status(text.context) } != 0 {
            return None;
        }
        text.layout = unsafe { pango_cairo_create_layout(text.context) };
        NonNull::new(text.layout)?;
        if let Some(language) = language.and_then(|value| CString::new(value.replace('_', "-")).ok()) {
            unsafe {
                let context = pango_layout_get_context(text.layout);
                pango_context_set_language(context, pango_language_from_string(language.as_ptr()));
                pango_layout_context_changed(text.layout);
            }
        }
        text.font = unsafe { pango_font_description_from_string(c"Sans".as_ptr()) };
        NonNull::new(text.font)?;
        Some(text)
    }

    fn measure(&mut self, size: f64) -> i32 {
        let mut width = 0;
        unsafe {
            pango_font_description_set_absolute_size(self.font, size * PANGO_SCALE);
            pango_layout_set_font_description(self.layout, self.font);
            pango_layout_get_pixel_size(self.layout, &mut width, ptr::null_mut());
        }
        width
    }

    pub(super) fn line(&mut self, text: &str, y: i32, size: i32, color: u32, center: i32, max_width: i32) {
        let Ok(length) = libc::c_int::try_from(text.len()) else { return; };
        unsafe { pango_layout_set_text(self.layout, text.as_ptr().cast(), length); }
        let size = f64::from(size);
        let mut width = self.measure(size);
        if width > max_width {
            width = self.measure(size * f64::from(max_width - 2) / f64::from(width));
        }
        let channel = |shift: u32| f64::from((color >> shift) & 255) / 255.0;
        unsafe {
            cairo_set_source_rgb(self.context, channel(16), channel(8), channel(0));
            cairo_move_to(self.context, f64::from(center - width / 2), f64::from(y));
            pango_cairo_show_layout(self.context, self.layout);
        }
    }
}

impl Drop for Text<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.font.is_null() {
                pango_font_description_free(self.font);
            }
            if !self.layout.is_null() {
                g_object_unref(self.layout);
            }
            if !self.context.is_null() {
                cairo_destroy(self.context);
            }
            if !self.surface.is_null() {
                cairo_surface_flush(self.surface);
                cairo_surface_destroy(self.surface);
            }
        }
    }
}
