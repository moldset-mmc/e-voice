// Render the production Cairo controls without creating a display or GTK session.
// rustc --edition 2021 tests/headless/draw.rs -o target/draw && target/draw qa
#[path = "../../src/ui/draw.rs"]
mod draw;
use draw::{Glyph, BUTTONS};
use std::{
    env,
    ffi::{c_char, c_void, CString},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

type Handle = *mut c_void;
#[link(name = "libcairo.so.2", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn cairo_image_surface_create(format: i32, w: i32, h: i32) -> Handle;
    fn cairo_create(surface: Handle) -> Handle;
    fn cairo_save(cr: Handle);
    fn cairo_translate(cr: Handle, x: f64, y: f64);
    fn cairo_scale(cr: Handle, x: f64, y: f64);
    fn cairo_restore(cr: Handle);
    fn cairo_status(cr: Handle) -> i32;
    fn cairo_surface_flush(surface: Handle);
    fn cairo_image_surface_get_data(surface: Handle) -> *const u8;
    fn cairo_image_surface_get_stride(surface: Handle) -> i32;
    fn cairo_surface_write_to_png(image: Handle, filename: *const c_char) -> i32;
    fn cairo_destroy(cr: Handle);
    fn cairo_surface_destroy(image: Handle);
}
fn render(out: &Path, state: Glyph, scale: i32) {
    let path = CString::new(out.as_os_str().as_bytes()).unwrap();
    // ARGB32 format, zero-initialized transparent background. The application
    // positions each glyph using exactly these GTK button bounds.
    unsafe {
        let surface = cairo_image_surface_create(0, 84 * scale, 54 * scale);
        let cr = cairo_create(surface);
        cairo_scale(cr, scale as f64, scale as f64);
        for (glyph, (x, y, size)) in [state, Glyph::Menu, Glyph::Exit].into_iter().zip(BUTTONS) {
            assert!(x >= 0 && y >= 0 && x + size <= 84 && y + size <= 54);
            cairo_save(cr);
            cairo_translate(cr, x as f64, y as f64);
            draw::paint(cr, glyph, false);
            cairo_restore(cr);
        }
        let status = cairo_status(cr);
        assert_eq!(status, 0);
        cairo_surface_flush(surface);
        let pixels = cairo_image_surface_get_data(surface);
        let stride = cairo_image_surface_get_stride(surface) as usize;
        assert!(!pixels.is_null() && stride >= (4 * 84 * scale) as usize);
        let alpha = |x: i32, y: i32| {
            let offset = (y * scale) as usize * stride + (x * scale * 4) as usize;
            (pixels.add(offset).cast::<u32>().read_unaligned() >> 24) as u8
        };
        for (x, y) in [(0, 0), (0, 53), (83, 0), (83, 53)] {
            assert_eq!(alpha(x, y), 0, "Opaque corner");
        }
        for (x, y, size) in BUTTONS {
            assert!(alpha(x + size / 2, y + size / 2) > 220, "Missing button");
        }
        let (x, y, d) = BUTTONS[2];
        assert_eq!(alpha(x + 2, y + d / 2), 0, "Close has a background");
        let center = ((y + d / 2) * scale) as usize * stride + ((x + d / 2) * scale * 4) as usize;
        assert_eq!(
            pixels.add(center).cast::<u32>().read_unaligned() & 0x00ff_ffff,
            0,
            "Close is not black"
        );
        let saved = cairo_surface_write_to_png(surface, path.as_ptr());
        cairo_destroy(cr);
        cairo_surface_destroy(surface);
        assert_eq!((status, saved), (0, 0));
    }
}
fn main() {
    let out = PathBuf::from(env::args_os().nth(1).expect("Output directory"));
    std::fs::create_dir_all(&out).unwrap();
    for scale in 1..=3 {
        let mut unique = std::collections::HashSet::new();
        for (label, glyph) in [
            ("ready", Glyph::Mic),
            ("recording", Glyph::Stop),
            ("working", Glyph::Wave),
        ] {
            let path = out.join(format!("mic-{label}-{scale}x.png"));
            render(&path, glyph, scale);
            let data = std::fs::read(path).unwrap();
            assert!(data.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert_eq!(data[25], 6, "Expect transparent RGBA PNG");
            assert!(unique.insert(data), "Two states have identical renders");
        }
    }
    println!("CAIRO_OK states=3 scales=3");
}
