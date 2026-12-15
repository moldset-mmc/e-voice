//! Minimal private GTK 3 ABI. All callers run on the application's main thread.
//! GTK owns child widgets. Top-level windows and the tray icon are released in shutdown.
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::ptr::null_mut;

pub type W = *mut c_void;
pub type Str = *const c_char;
#[repr(C)]
#[derive(Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
#[link(name = "libgtk-3.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    pub fn gtk_init_check(argc: *mut c_int, argv: *mut *mut *mut c_char) -> c_int;
    pub fn gtk_window_new(typ: i32) -> W;
    pub fn gtk_window_iconify(w: W);
    pub fn gtk_window_set_title(w: W, title: Str);
    pub fn gtk_window_set_resizable(w: W, yes: i32);
    pub fn gtk_window_set_default_size(w: W, width: i32, height: i32);
    pub fn gtk_window_set_icon_name(w: W, name: Str);
    pub fn gtk_window_set_icon_from_file(w: W, filename: Str, err: *mut W) -> i32;
    pub fn gtk_window_set_position(w: W, mode: i32);
    pub fn gtk_window_set_keep_above(w: W, yes: i32);
    pub fn gtk_window_set_decorated(w: W, yes: i32);
    pub fn gtk_window_set_skip_pager_hint(w: W, yes: i32);
    pub fn gtk_window_set_skip_taskbar_hint(w: W, yes: i32);
    pub fn gtk_window_set_focus_on_map(w: W, yes: i32);
    pub fn gtk_window_set_accept_focus(w: W, yes: i32);
    pub fn gtk_window_is_active(w: W) -> i32;
    pub fn gtk_window_present(w: W);
    pub fn gtk_window_move(w: W, x: i32, y: i32);
    pub fn gtk_window_get_size(w: W, width: *mut i32, height: *mut i32);
    pub fn gtk_window_begin_move_drag(w: W, button: i32, x: i32, y: i32, time: u32);
    pub fn gtk_box_new(orientation: i32, gap: i32) -> W;
    pub fn gtk_box_pack_start(w: W, child: W, expand: i32, fill: i32, pad: u32);
    pub fn gtk_container_add(w: W, child: W);
    pub fn gtk_container_set_border_width(w: W, width: u32);
    pub fn gtk_label_new(text: Str) -> W;
    pub fn gtk_label_set_text(w: W, text: Str);
    pub fn gtk_label_get_text(w: W) -> Str;
    pub fn gtk_label_set_xalign(w: W, x: f32);
    pub fn gtk_label_set_line_wrap(w: W, wrap: i32);
    pub fn gtk_label_set_max_width_chars(w: W, n: i32);
    pub fn gtk_label_set_mnemonic_widget(w: W, target: W);
    pub fn gtk_button_new_with_label(text: Str) -> W;
    pub fn gtk_button_new() -> W;
    pub fn gtk_button_set_label(w: W, text: Str);
    pub fn gtk_link_button_new_with_label(uri: Str, label: Str) -> W;
    pub fn gtk_fixed_new() -> W;
    pub fn gtk_fixed_put(fixed: W, item: W, x: i32, y: i32);
    pub fn gtk_widget_get_name(w: W) -> Str;
    pub fn gtk_widget_get_state_flags(w: W) -> u32;
    pub fn gtk_widget_queue_draw(w: W);
    pub fn gtk_widget_set_visual(w: W, v: W);
    pub fn gtk_widget_input_shape_combine_region(w: W, r: W);
    pub fn gtk_widget_shape_combine_region(w: W, r: W);
    pub fn gtk_widget_set_valign(w: W, a: i32);
    pub fn gtk_widget_set_halign(w: W, a: i32);
    pub fn gtk_widget_set_margin_top(w: W, n: i32);
    pub fn gtk_label_set_ellipsize(w: W, n: i32);
    pub fn gtk_widget_grab_focus(w: W);
    pub fn gtk_window_set_titlebar(w: W, bar: W);
    pub fn gtk_window_set_role(w: W, role: Str);
    pub fn gtk_switch_new() -> W;
    pub fn gtk_switch_get_active(w: W) -> i32;
    pub fn gtk_switch_set_active(w: W, state: i32);
    pub fn gtk_check_menu_item_new_with_label(label: Str) -> W;
    pub fn gtk_check_menu_item_get_active(w: W) -> i32;
    pub fn gtk_check_menu_item_set_active(w: W, state: i32);
    pub fn gtk_image_new_from_surface(surface: W) -> W;
    pub fn gtk_combo_box_text_new() -> W;
    pub fn gtk_combo_box_text_append_text(w: W, text: Str);
    pub fn gtk_combo_box_text_remove_all(w: W);
    pub fn gtk_combo_box_get_active(w: W) -> i32;
    pub fn gtk_combo_box_set_active(w: W, n: i32);
    pub fn gtk_separator_new(orientation: i32) -> W;
    pub fn gtk_scrolled_window_new(a: W, b: W) -> W;
    pub fn gtk_scrolled_window_set_policy(w: W, x: i32, y: i32);
    pub fn gtk_scrolled_window_set_min_content_height(w: W, h: i32);
    pub fn gtk_text_view_new() -> W;
    pub fn gtk_text_view_get_buffer(w: W) -> W;
    pub fn gtk_text_view_set_editable(w: W, yes: i32);
    pub fn gtk_text_view_set_cursor_visible(w: W, yes: i32);
    pub fn gtk_text_view_set_wrap_mode(w: W, mode: i32);
    pub fn gtk_text_buffer_set_text(w: W, text: Str, n: i32);
    pub fn gtk_widget_set_name(w: W, name: Str);
    pub fn gtk_widget_set_size_request(w: W, width: i32, height: i32);
    pub fn gtk_widget_set_tooltip_text(w: W, text: Str);
    pub fn gtk_widget_set_sensitive(w: W, yes: i32);
    pub fn gtk_widget_set_visible(w: W, yes: i32);
    pub fn gtk_widget_get_visible(w: W) -> i32;
    pub fn gtk_widget_set_can_focus(w: W, yes: i32);
    pub fn gtk_widget_show(w: W);
    pub fn gtk_widget_show_all(w: W);
    pub fn gtk_widget_hide(w: W);
    pub fn gtk_widget_destroy(w: W);
    pub fn gtk_widget_get_window(w: W) -> W;
    pub fn gtk_widget_get_scale_factor(w: W) -> i32;
    pub fn gtk_widget_get_allocated_width(w: W) -> i32;
    pub fn gtk_widget_get_allocated_height(w: W) -> i32;
    pub fn gtk_widget_add_events(w: W, events: i32);
    pub fn gtk_menu_button_new() -> W;
    pub fn gtk_menu_button_set_popup(w: W, menu: W);
    pub fn gtk_menu_new() -> W;
    pub fn gtk_menu_item_new_with_label(text: Str) -> W;
    pub fn gtk_menu_item_set_label(w: W, text: Str);
    pub fn gtk_menu_shell_append(w: W, item: W);
    pub fn gtk_menu_popup_at_pointer(w: W, event: W);
    pub fn gtk_status_icon_new_from_icon_name(name: Str) -> W;
    pub fn gtk_status_icon_set_from_file(w: W, path: Str);
    pub fn gtk_status_icon_set_tooltip_text(w: W, text: Str);
    pub fn gtk_status_icon_set_visible(w: W, visible: i32);
    pub fn gtk_clipboard_get(selection: W) -> W;
    pub fn gtk_clipboard_set_text(cb: W, text: Str, n: i32);
    pub fn gtk_css_provider_new() -> W;
    pub fn gtk_css_provider_load_from_data(w: W, css: Str, length: isize, error: *mut W) -> i32;
    pub fn gtk_style_context_add_provider_for_screen(screen: W, provider: W, priority: u32);
}
#[link(name = "libgdk-3.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    pub fn gdk_display_sync(display: W);
    pub fn gdk_display_get_default() -> W;
    pub fn gdk_display_get_primary_monitor(d: W) -> W;
    pub fn gdk_display_get_monitor(d: W, n: i32) -> W;
    pub fn gdk_display_get_monitor_at_point(d: W, x: i32, y: i32) -> W;
    pub fn gdk_monitor_get_workarea(m: W, r: *mut Rect);
    pub fn gdk_screen_get_rgba_visual(screen: W) -> W;
    pub fn gdk_screen_is_composited(screen: W) -> i32;
    pub fn gdk_cairo_surface_create_from_pixbuf(pixbuf: W, scale: i32, window: W) -> W;
    pub fn gdk_screen_get_default() -> W;
    pub fn gdk_atom_intern_static_string(name: Str) -> W;
    pub fn gdk_event_get_button(event: W, button: *mut u32) -> i32;
    pub fn gdk_event_get_keyval(event: W, key: *mut u32) -> i32;
    pub fn gdk_event_get_root_coords(event: W, x: *mut f64, y: *mut f64) -> i32;
    pub fn gdk_event_get_time(event: W) -> u32;
    pub fn gdk_pixbuf_get_from_window(w: W, x: i32, y: i32, width: i32, height: i32) -> W;
}
#[link(
    name = "libgdk_pixbuf-2.0.so.0",
    kind = "dylib",
    modifiers = "+verbatim"
)]
extern "C" {
    pub fn gdk_pixbuf_new_from_file_at_scale(
        path: Str,
        width: i32,
        height: i32,
        preserve: i32,
        error: *mut W,
    ) -> W;
    pub fn gdk_pixbuf_savev(
        w: W,
        path: Str,
        typ: Str,
        keys: *mut *mut c_char,
        values: *mut *mut c_char,
        err: *mut W,
    ) -> i32;
}
#[link(name = "libgobject-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    pub fn g_object_unref(w: W);
    fn g_signal_connect_data(
        w: W,
        name: Str,
        callback: unsafe extern "C" fn(),
        data: W,
        cleanup: W,
        flags: c_uint,
    ) -> std::ffi::c_ulong;
}
#[link(name = "libglib-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    pub fn g_main_context_iteration(ctx: W, block: i32) -> i32;
    pub fn g_timeout_add(interval: u32, callback: unsafe extern "C" fn(W) -> i32, data: W) -> u32;
    pub fn g_source_remove(id: u32) -> i32;
}
/// Each callback must have the C signature of the signal to which it is connected.
/// Data must outlive the GTK object; this module uses only statics and sibling widgets.
pub unsafe fn on(w: W, signal: &'static CStr, callback: *const (), data: W) {
    g_signal_connect_data(
        w,
        signal.as_ptr(),
        std::mem::transmute::<*const (), unsafe extern "C" fn()>(callback),
        data,
        null_mut(),
        0,
    );
}
pub fn cs(s: &str) -> CString {
    CString::new(s).unwrap_or_default()
}
pub unsafe fn name(w: W, id: &str) -> W {
    gtk_widget_set_name(w, cs(id).as_ptr());
    w
}
pub unsafe fn row(gap: i32) -> W {
    gtk_box_new(0, gap)
}
pub unsafe fn column(gap: i32) -> W {
    gtk_box_new(1, gap)
}
pub unsafe fn add(parent: W, w: W, fill: bool) -> W {
    gtk_box_pack_start(parent, w, fill as i32, 1, 0);
    w
}
pub unsafe fn label(value: &str, id: &str) -> W {
    let w = name(gtk_label_new(cs(value).as_ptr()), id);
    gtk_label_set_xalign(w, 0.);
    w
}
pub unsafe fn update(w: W, s: &str) {
    gtk_label_set_text(w, cs(s).as_ptr())
}
pub unsafe fn tip(w: W, s: &str) {
    gtk_widget_set_tooltip_text(w, cs(s).as_ptr())
}
pub unsafe fn markup(w: W, x: &str) {
    gtk_button_set_label(w, cs(x).as_ptr());
}
pub unsafe fn shot(w: W, path: &str) -> bool {
    let win = gtk_widget_get_window(w);
    if win.is_null() {
        return false;
    }
    let pixbuf = gdk_pixbuf_get_from_window(
        win,
        0,
        0,
        gtk_widget_get_allocated_width(w),
        gtk_widget_get_allocated_height(w),
    );
    if pixbuf.is_null() {
        return false;
    }
    let ok = gdk_pixbuf_savev(
        pixbuf,
        cs(path).as_ptr(),
        c"png".as_ptr(),
        null_mut(),
        null_mut(),
        null_mut(),
    ) != 0;
    g_object_unref(pixbuf);
    ok
}

#[link(name = "libcairo.so.2", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    pub fn cairo_region_create_rectangles(r: *const Rect, n: i32) -> W;
    pub fn cairo_region_destroy(w: W);
    pub fn cairo_surface_destroy(w: W);
}
pub unsafe fn logo(parent: W) -> W {
    if let Ok(exe) = std::env::current_exe() {
        let path = exe.with_file_name("EVECTUM.png");
        let scale = gtk_widget_get_scale_factor(parent).max(1);
        let pix = gdk_pixbuf_new_from_file_at_scale(
            cs(&path.to_string_lossy()).as_ptr(),
            136 * scale,
            27 * scale,
            1,
            null_mut(),
        );
        if !pix.is_null() {
            let surface = gdk_cairo_surface_create_from_pixbuf(pix, scale, null_mut());
            g_object_unref(pix);
            if !surface.is_null() {
                let image = gtk_image_new_from_surface(surface);
                cairo_surface_destroy(surface);
                return image;
            }
        }
    }
    let fallback = label("E V E C T U M", "wordmark");
    gtk_label_set_xalign(fallback, 0.5);
    fallback
}
