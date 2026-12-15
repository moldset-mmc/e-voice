//! GTK passes a Cairo context already scaled for this monitor. All dimensions
//! below are logical pixels. The compact palette therefore stays sharp at 2×.
use std::f64::consts::PI;
use std::ffi::c_void;

type Cr = *mut c_void;
pub const BUTTONS: [(i32, i32, i32); 3] = [(30, 0, 54), (0, 2, 25), (2, 31, 21)];

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Mic,
    Stop,
    Wave,
    Menu,
    Exit,
}

#[link(name = "libcairo.so.2", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn cairo_set_source_rgba(cr: Cr, r: f64, g: f64, b: f64, a: f64);
    fn cairo_arc(cr: Cr, x: f64, y: f64, r: f64, start: f64, end: f64);
    fn cairo_move_to(cr: Cr, x: f64, y: f64);
    fn cairo_line_to(cr: Cr, x: f64, y: f64);
    fn cairo_fill(cr: Cr);
    fn cairo_stroke(cr: Cr);
    fn cairo_set_line_width(cr: Cr, n: f64);
    fn cairo_set_line_cap(cr: Cr, n: i32);
    fn cairo_set_line_join(cr: Cr, n: i32);
    fn cairo_translate(cr: Cr, x: f64, y: f64);
}

unsafe fn tint(cr: Cr, color: u32, alpha: f64) {
    let channel = |n: u32| ((color >> n) & 255) as f64 / 255.;
    cairo_set_source_rgba(cr, channel(16), channel(8), channel(0), alpha);
}
unsafe fn disc(cr: Cr, r: f64, color: u32, alpha: f64) {
    tint(cr, color, alpha);
    cairo_arc(cr, 0., 0., r, 0., 2. * PI);
    cairo_fill(cr);
}
unsafe fn line(cr: Cr, start: (f64, f64), end: (f64, f64)) {
    cairo_move_to(cr, start.0, start.1);
    cairo_line_to(cr, end.0, end.1);
}

/// Caller owns the Cairo state (save before painting, restore after).
pub unsafe fn paint(cr: Cr, glyph: Glyph, hover: bool) {
    let (r, face, color) = match glyph {
        Glyph::Menu => (12.5, 9.4, 0x566d76),
        Glyph::Exit => (10.5, 9.6, if hover { 0x9c4349 } else { 0x3c505b }),
        Glyph::Stop => (27., 21.5, 0x9e3e41),
        _ => (27., 21.5, 0x406061),
    };
    cairo_translate(cr, r, r);
    cairo_set_line_cap(cr, 1);
    cairo_set_line_join(cr, 1);
    if glyph != Glyph::Exit {
        disc(cr, r - 0.4, 0xe4faf7, 0.85);
        tint(cr, 0x49666d, 0.88);
        cairo_set_line_width(cr, 1.);
        cairo_arc(cr, 0., 0., r - 0.7, -0.89, 3.45);
        cairo_stroke(cr);
    }
    disc(
        cr,
        face + 0.6,
        if glyph == Glyph::Exit {
            0x5c757e
        } else {
            0x90cdc9
        },
        0.85,
    );
    disc(cr, face, color, 0.98);
    if hover && glyph != Glyph::Exit {
        disc(cr, face, 0xd5fffc, 0.13);
    }
    if glyph == Glyph::Menu {
        for dx in [-4., 0., 4.] {
            cairo_translate(cr, dx, 0.);
            disc(cr, 1.95, 0x172e3a, 0.9);
            disc(cr, 1.2, 0xf2f9fd, 1.);
            cairo_translate(cr, -dx, 0.);
        }
        return;
    }
    // A thin dark keyline keeps the white marks readable even over light art.
    for outline in [true, false] {
        let thickness = if glyph == Glyph::Exit { 1.45 } else { 2.15 };
        tint(
            cr,
            if outline { 0x10252c } else { 0xf1fafb },
            if outline { 0.9 } else { 1. },
        );
        cairo_set_line_width(cr, thickness + if outline { 1.75 } else { 0. });
        match glyph {
            Glyph::Mic => {
                cairo_move_to(cr, -3., -7.);
                cairo_arc(cr, 0., -7., 3., PI, 2. * PI);
                cairo_line_to(cr, 3., 0.);
                cairo_arc(cr, 0., 0., 3., 0., PI);
                cairo_line_to(cr, -3., -7.);
                cairo_move_to(cr, 7.2, 1.);
                cairo_arc(cr, 0., 1., 7.2, 0., PI);
                line(cr, (0., 8.2), (0., 12.));
                line(cr, (-3.5, 12.), (3.5, 12.));
            }
            Glyph::Exit => {
                line(cr, (-3.4, -3.4), (3.4, 3.4));
                line(cr, (3.4, -3.4), (-3.4, 3.4));
            }
            Glyph::Stop => {
                cairo_set_line_width(cr, if outline { 17. } else { 14. });
                cairo_set_line_cap(cr, 2);
                line(cr, (-0.5, 0.), (0.5, 0.));
            }
            Glyph::Wave => {
                for (x, h) in [(-10., 2.), (-5., 6.), (0., 10.), (5., 5.), (10., 2.)] {
                    line(cr, (x, -h), (x, h));
                }
            }
            Glyph::Menu => {}
        }
        cairo_stroke(cr);
    }
}
