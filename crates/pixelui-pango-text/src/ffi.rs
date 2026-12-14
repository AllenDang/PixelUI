//! Minimal ABI surface shared by Pango 1.50 and Cairo 1.16.
use std::ffi::{c_char, c_void};
pub(crate) type Ptr = *mut c_void;

#[derive(Default)]
#[repr(C)]
pub(crate) struct Rect {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

// The experiment uses distribution runtime sonames, not developer symlinks or
// a library shipped next to the binary.
#[link(name = "libpango-1.0.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    pub(crate) fn pango_font_map_create_context(map: Ptr) -> Ptr;
    pub(crate) fn pango_font_description_new() -> Ptr;
    pub(crate) fn pango_font_description_free(description: Ptr);
    pub(crate) fn pango_font_description_set_family(description: Ptr, family: *const c_char);
    pub(crate) fn pango_font_description_set_absolute_size(description: Ptr, size: f64);
    pub(crate) fn pango_layout_new(context: Ptr) -> Ptr;
    pub(crate) fn pango_layout_set_font_description(layout: Ptr, description: Ptr);
    pub(crate) fn pango_layout_set_text(layout: Ptr, text: *const c_char, length: i32);
    pub(crate) fn pango_layout_set_width(layout: Ptr, width: i32);
    pub(crate) fn pango_layout_set_wrap(layout: Ptr, wrap: i32);
    pub(crate) fn pango_layout_set_ellipsize(layout: Ptr, mode: i32);
    pub(crate) fn pango_layout_get_iter(layout: Ptr) -> Ptr;
    pub(crate) fn pango_layout_iter_free(iter: Ptr);
    pub(crate) fn pango_layout_iter_get_line_readonly(iter: Ptr) -> Ptr;
    pub(crate) fn pango_layout_iter_next_line(iter: Ptr) -> i32;
    pub(crate) fn pango_layout_iter_get_line_extents(iter: Ptr, ink: *mut Rect, logical: *mut Rect);
    pub(crate) fn pango_layout_line_get_start_index(line: Ptr) -> i32;
    pub(crate) fn pango_layout_line_get_length(line: Ptr) -> i32;
    pub(crate) fn pango_layout_line_get_extents(line: Ptr, ink: *mut Rect, logical: *mut Rect);
    pub(crate) fn pango_layout_line_index_to_x(line: Ptr, index: i32, trailing: i32, x: *mut i32);
    pub(crate) fn pango_layout_line_x_to_index(
        line: Ptr,
        x: i32,
        index: *mut i32,
        trailing: *mut i32,
    ) -> i32;
    pub(crate) fn pango_layout_line_get_x_ranges(
        line: Ptr,
        start: i32,
        end: i32,
        ranges: *mut *mut i32,
        n_ranges: *mut i32,
    );
}

#[link(
    name = "libpangocairo-1.0.so.0",
    kind = "dylib",
    modifiers = "+verbatim"
)]
unsafe extern "C" {
    pub(crate) fn pango_cairo_font_map_get_default() -> Ptr;
    pub(crate) fn pango_cairo_show_layout_line(cr: Ptr, line: Ptr);
}

#[link(name = "libgobject-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    pub(crate) fn g_object_unref(object: Ptr);
}

#[link(name = "libglib-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    pub(crate) fn g_free(allocation: Ptr);
}

#[link(name = "libcairo.so.2", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    pub(crate) fn cairo_image_surface_create(format: i32, width: i32, height: i32) -> Ptr;
    pub(crate) fn cairo_image_surface_get_data(surface: Ptr) -> *mut u8;
    pub(crate) fn cairo_image_surface_get_stride(surface: Ptr) -> i32;
    pub(crate) fn cairo_surface_destroy(surface: Ptr);
    pub(crate) fn cairo_surface_status(surface: Ptr) -> i32;
    pub(crate) fn cairo_surface_flush(surface: Ptr);
    pub(crate) fn cairo_create(surface: Ptr) -> Ptr;
    pub(crate) fn cairo_destroy(cr: Ptr);
    pub(crate) fn cairo_status(cr: Ptr) -> i32;
    pub(crate) fn cairo_set_operator(cr: Ptr, op: i32);
    pub(crate) fn cairo_paint(cr: Ptr);
    pub(crate) fn cairo_move_to(cr: Ptr, x: f64, y: f64);
    pub(crate) fn cairo_set_source_rgba(cr: Ptr, red: f64, green: f64, blue: f64, alpha: f64);
}
