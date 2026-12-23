//! A non-focusing, three-button overlay. The input region is the union of
//! the visible circles. Empty corners remain clickable in the target app.
use super::{
    connect,
    draw::{self, Glyph, BUTTONS},
    gtk::*,
    post,
};
use std::{cell::Cell, ffi::CStr, ptr::null_mut};

thread_local! {
    static PRESS: Cell<Option<(i32,i32)>> = const { Cell::new(None) };
}
fn moved((x, y): (i32, i32), (a, b): (i32, i32)) -> bool {
    x.abs_diff(a) > 4 || y.abs_diff(b) > 4
}
unsafe fn coords(e: W) -> Option<(i32, i32)> {
    let (mut x, mut y) = (0., 0.);
    (gdk_event_get_root_coords(e, &mut x, &mut y) != 0).then_some((x as i32, y as i32))
}
unsafe extern "C" fn press(_: W, e: W, _: W) -> i32 {
    let mut b = 0;
    if gdk_event_get_button(e, &mut b) != 0 && b == 1 {
        PRESS.set(coords(e));
        post("touch");
        return 1;
    }
    0
}
unsafe extern "C" fn motion(_: W, e: W, window: W) -> i32 {
    if let (Some(origin), Some(point)) = (PRESS.get(), coords(e)) {
        if moved(origin, point) {
            PRESS.set(None);
            gtk_window_begin_move_drag(window, 1, point.0, point.1, gdk_event_get_time(e));
            post("touch");
            return 1;
        }
    }
    0
}
unsafe extern "C" fn release(_: W, e: W, _: W) -> i32 {
    let mut b = 0;
    if gdk_event_get_button(e, &mut b) != 0 && b == 1 {
        if let (Some(start), Some(end)) = (PRESS.take(), coords(e)) {
            if !moved(start, end) {
                post("toggle");
            }
        }
        return 1;
    }
    0
}
unsafe extern "C" fn draw_button(w: W, cr: W, _: W) -> i32 {
    let glyph = match CStr::from_ptr(gtk_widget_get_name(w)).to_bytes() {
        b"more" => Glyph::Menu,
        b"exit" => Glyph::Exit,
        b"stop" => Glyph::Stop,
        b"busy" => Glyph::Wave,
        _ => Glyph::Mic,
    };
    let hover = gtk_widget_get_state_flags(w) & 3 != 0;
    draw::paint(cr, glyph, hover);
    1
}
fn outline(visible_only: bool) -> Vec<Rect> {
    let mut rows = Vec::new();
    for (slot, (x, y, d)) in BUTTONS.into_iter().enumerate() {
        if slot == 2 && visible_only {
            // No compositor: shape just the black strokes, not a round
            // opaque window. The input region still uses the normal target.
            for j in 0..d {
                for i in 0..d {
                    let dx = (i as f64 + 0.5 - d as f64 / 2.).abs();
                    let dy = (j as f64 + 0.5 - d as f64 / 2.).abs();
                    let along = ((dx + dy) / 2.).min(4.5);
                    if (dx - along).hypot(dy - along) <= 1.25 {
                        rows.push(Rect {
                            x: x + i,
                            y: y + j,
                            width: 1,
                            height: 1,
                        });
                    }
                }
            }
            continue;
        }
        let radius = d as f64 / 2.;
        for i in 0..d {
            let dy = i as f64 + 0.5 - radius;
            let inset = (radius - (radius * radius - dy * dy).sqrt()).round() as i32;
            rows.push(Rect {
                x: x + inset,
                y: y + i,
                width: d - 2 * inset,
                height: 1,
            });
        }
    }
    rows
}
unsafe extern "C" fn shape(w: W, _: W) {
    let rows = outline(false);
    let region = cairo_region_create_rectangles(rows.as_ptr(), rows.len() as i32);
    gtk_widget_input_shape_combine_region(w, region);
    let screen = gdk_screen_get_default();
    // X11 with no compositor must use the window shape, not alpha alone.
    if gdk_screen_is_composited(screen) == 0 || gdk_screen_get_rgba_visual(screen).is_null() {
        let visible_rows = outline(true);
        let visible =
            cairo_region_create_rectangles(visible_rows.as_ptr(), visible_rows.len() as i32);
        gtk_widget_shape_combine_region(w, visible);
        cairo_region_destroy(visible);
    } else {
        gtk_widget_shape_combine_region(w, null_mut());
    }
    cairo_region_destroy(region);
}

pub(super) unsafe fn create() -> (W, W, W, W) {
    let w = name(gtk_window_new(0), "bubble");
    let visual = gdk_screen_get_rgba_visual(gdk_screen_get_default());
    if !visual.is_null() {
        gtk_widget_set_visual(w, visual);
    }
    gtk_window_set_title(w, c"E-Voice".as_ptr());
    gtk_window_set_role(w, c"evoice-microphone".as_ptr());
    gtk_window_set_keep_above(w, 1);
    gtk_window_set_resizable(w, 0);
    gtk_window_set_accept_focus(w, 0);
    gtk_window_set_focus_on_map(w, 0);
    gtk_window_set_skip_taskbar_hint(w, 1);
    gtk_window_set_skip_pager_hint(w, 1);
    gtk_window_set_decorated(w, 0);
    on(w, c"realize", shape as *const _, null_mut());
    on(w, c"composited-changed", shape as *const _, null_mut());
    let container = gtk_fixed_new();
    gtk_container_add(w, container);
    let make = |slot: usize, item: W, id: &str| {
        let (x, y, size) = BUTTONS[slot];
        name(item, id);
        gtk_widget_set_can_focus(item, 0);
        gtk_widget_set_size_request(item, size, size);
        gtk_fixed_put(container, item, x, y);
        on(item, c"draw", draw_button as *const _, null_mut());
        item
    };
    let mic = make(0, gtk_button_new(), "primary");
    let more = make(1, gtk_menu_button_new(), "more");
    let quit = make(2, gtk_button_new(), "exit");
    connect(quit, c"clicked", &"quit");
    gtk_widget_add_events(mic, (1 << 8) | (1 << 9) | (1 << 5));
    on(mic, c"button-press-event", press as *const _, null_mut());
    on(
        mic,
        c"button-release-event",
        release as *const _,
        null_mut(),
    );
    on(mic, c"motion-notify-event", motion as *const _, w);
    (w, mic, more, quit)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_corners_and_no_overlap() {
        let shape = outline(false);
        let count = |x: i32, y: i32| {
            shape
                .iter()
                .filter(|r| r.y == y && x >= r.x && x < r.x + r.width)
                .count()
        };
        for (x, y, d) in BUTTONS {
            assert_eq!(count(x, y), 0);
            assert_eq!(count(x + d / 2, y + d / 2), 1);
        }
        for y in 0..54 {
            for x in 0..84 {
                assert!(count(x, y) <= 1);
            }
        }
        assert!(shape.iter().all(|r| r.width > 0
            && r.x >= 0
            && r.x + r.width <= 84
            && r.y >= 0
            && r.y < 54));
    }
    #[test]
    fn uncomposited_shape_has_no_round_close_background() {
        let (x, y, d) = BUTTONS[2];
        let visible = outline(true);
        let inside = |px, py| {
            visible
                .iter()
                .any(|r| r.y == py && px >= r.x && px < r.x + r.width)
        };
        assert!(inside(x + d / 2, y + d / 2));
        assert!(!inside(x + 2, y + d / 2));
    }
    #[test]
    fn drag_is_not_toggle() {
        assert!(!moved((12, 10), (15, 8)));
        assert!(moved((12, 10), (7, 8)));
        assert!(moved((-110, 22), (-110, 29)));
    }
}
