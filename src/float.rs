use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::{w, Result};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    EndPaint, InvalidateRect, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC, PAINTSTRUCT,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, IsWindowVisible, KillTimer,
    LoadCursorW, PostMessageW, RegisterClassW, SetTimer, SetWindowPos, ShowWindow,
    UpdateLayeredWindow, IDC_HAND, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WINDOW_EX_STYLE, WM_APP, WM_CAPTURECHANGED, WM_DPICHANGED,
    WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::gui::DictationState;
use crate::ui_theme::{self, Dpi};

const MICROPHONE: i32 = 48;
const MENU: i32 = 22;
const CLOSE: i32 = 18;
const GAP: i32 = 4;
const MENU_ATLAS: i32 = 32;
const AUTO_HIDE_DELAY: Duration = Duration::from_secs(10);
const AUTO_HIDE_TIMER: usize = 1;
const WM_DICTATION_CHANGED: u32 = WM_APP + 21;

// E Voice v1.1.5 microphone glyphs on our translucent, state-tinted discs.
// The atlas is premultiplied BGRA, top-down.
// Each scale (1×, 2×) contains ready, recording, transcribing and menu discs.
// The three frames of each disc are resting, hovered and pressed.
const ATLAS_BYTES_1X: usize =
    (3 * MICROPHONE * MICROPHONE + MENU_ATLAS * MENU_ATLAS) as usize * 3 * 4;
const GLASS: &[u8; 5 * ATLAS_BYTES_1X] = include_bytes!("../assets/float-glass.bgra");
static CONTROL: OnceLock<HWND> = OnceLock::new();

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Microphone,
    Menu,
    Close,
}

#[derive(Clone, Copy)]
struct Press {
    part: Part,
    cursor: POINT,
    origin: POINT,
    moved: bool,
}

thread_local! {
    static MENU_LEFT: Cell<bool> = const { Cell::new(true) };
    static HOVER: Cell<Option<Part>> = const { Cell::new(None) };
    static PRESS: Cell<Option<Press>> = const { Cell::new(None) };
    static AUTO_HIDE: Cell<bool> = const { Cell::new(false) };
    static HIDE_AT: Cell<Option<Instant>> = const { Cell::new(None) };
}

struct Layout {
    microphone: i32,
    menu: i32,
    close: i32,
    gap: i32,
}

impl Layout {
    fn new(dpi: Dpi) -> Self {
        Self {
            microphone: dpi.px(MICROPHONE),
            menu: dpi.px(MENU),
            close: dpi.px(CLOSE),
            gap: dpi.px(GAP),
        }
    }

    fn width(&self) -> i32 {
        self.menu + self.gap + self.microphone
    }

    fn menu_x(&self) -> i32 {
        if MENU_LEFT.get() {
            0
        } else {
            self.microphone + self.gap
        }
    }

    fn close_x(&self) -> i32 {
        self.menu_x()
            + (self.menu - self.close) / 2
            + if MENU_LEFT.get() { self.gap } else { -self.gap }
    }

    fn close_y(&self) -> i32 {
        self.menu_y() + self.menu + self.gap
    }

    fn microphone_x(&self) -> i32 {
        if MENU_LEFT.get() {
            self.menu + self.gap
        } else {
            0
        }
    }

    fn menu_y(&self) -> i32 {
        (self.microphone - self.menu - self.gap - self.close) / 2
    }

    fn part(&self, point: POINT) -> Option<Part> {
        fn contains(x: i32, y: i32, diameter: i32) -> bool {
            if x < 0 || y < 0 || x >= diameter || y >= diameter {
                return false;
            }
            let x = 2 * x + 1 - diameter;
            let y = 2 * y + 1 - diameter;
            x * x + y * y <= diameter * diameter
        }

        if contains(point.x - self.microphone_x(), point.y, self.microphone) {
            Some(Part::Microphone)
        } else if contains(point.x - self.menu_x(), point.y - self.menu_y(), self.menu) {
            Some(Part::Menu)
        } else if contains(
            point.x - self.close_x(),
            point.y - self.close_y(),
            self.close,
        ) {
            Some(Part::Close)
        } else {
            None
        }
    }
}

/// A layered window keeps the underlying editor focused even while it is dragged.
pub fn create(instance: HINSTANCE) -> HWND {
    unsafe {
        let class = w!("EVoiceFloat");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: crate::branding::window_icon(instance),
            hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return HWND::default();
        }

        let dpi = Dpi::new(GetDpiForSystem());
        let layout = Layout::new(dpi);
        let work = ui_theme::work_area(POINT::default());
        let start = ui_theme::fit(
            POINT {
                x: work.right - layout.width() - dpi.px(24),
                y: work.bottom - layout.microphone - dpi.px(36),
            },
            layout.width(),
            layout.microphone,
            work,
        );
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(
                WS_EX_LAYERED.0 | WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0,
            ),
            class,
            w!("E Voice — плавающий микрофон"),
            WS_POPUP,
            start.x,
            start.y,
            layout.width(),
            layout.microphone,
            None,
            None,
            instance,
            None,
        );
        if hwnd.0 != 0 {
            if update_surface(hwnd, None).is_err() {
                let _ = DestroyWindow(hwnd);
                return HWND::default();
            }
            let _ = CONTROL.set(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        hwnd
    }
}

pub(crate) fn available() -> bool {
    CONTROL.get().is_some()
}

pub(crate) fn visible() -> bool {
    CONTROL
        .get()
        .is_some_and(|hwnd| unsafe { IsWindowVisible(*hwnd).as_bool() })
}

pub(crate) fn set_visible(show: bool) {
    let Some(&hwnd) = CONTROL.get() else {
        return;
    };
    unsafe {
        if !show {
            HOVER.set(None);
            if PRESS.take().is_some() {
                let _ = ReleaseCapture();
            }
        }
        let _ = ShowWindow(hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
    if !show {
        crate::control_menu::close();
    }
    activity();
}

pub(crate) fn set_auto_hide(enabled: bool) {
    AUTO_HIDE.set(enabled);
    activity();
}

fn idle() -> bool {
    AUTO_HIDE.get()
        && visible()
        && HOVER.get().is_none()
        && PRESS.get().is_none()
        && !crate::control_menu::is_open()
        && crate::gui::dictation_state() == DictationState::Ready
}

/// Called by window handlers on the UI thread after interaction or a state change.
pub(crate) fn activity() {
    if let Some(&hwnd) = CONTROL.get() {
        unsafe {
            let _ = KillTimer(hwnd, AUTO_HIDE_TIMER);
            let deadline = idle().then(|| Instant::now() + AUTO_HIDE_DELAY);
            if deadline.is_some() {
                let _ = SetTimer(
                    hwnd,
                    AUTO_HIDE_TIMER,
                    AUTO_HIDE_DELAY.as_millis() as u32,
                    None,
                );
            }
            HIDE_AT.set(deadline);
        }
    }
}

pub(crate) fn dictation_changed() {
    if let Some(&hwnd) = CONTROL.get() {
        unsafe {
            let _ = PostMessageW(hwnd, WM_DICTATION_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

pub(crate) fn menu_anchor() -> Option<RECT> {
    let hwnd = *CONTROL.get()?;
    let mut rect = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut rect).ok()?;
    }
    let layout = Layout::new(Dpi::for_window(hwnd));
    rect.left += layout.menu_x();
    rect.right = rect.left + layout.menu;
    Some(rect)
}

fn summon_position(cursor: POINT, work: RECT, layout: &Layout, gap: i32) -> POINT {
    let center_left = cursor.x - layout.microphone / 2;
    let show_left = center_left - layout.menu - layout.gap >= work.left
        || center_left + layout.width() > work.right;
    MENU_LEFT.set(show_left);
    let above = cursor.y - gap - layout.microphone;
    let below = cursor.y + gap;
    let y = if above >= work.top || below + layout.microphone > work.bottom {
        above
    } else {
        below
    };
    ui_theme::fit(
        POINT {
            x: center_left - layout.microphone_x(),
            y,
        },
        layout.width(),
        layout.microphone,
        work,
    )
}

pub(crate) fn summon_at(cursor: POINT) {
    let Some(&hwnd) = CONTROL.get() else {
        return;
    };
    let work = ui_theme::work_area(cursor);
    let mut layout = Layout::new(Dpi::for_window(hwnd));
    let place = |layout: &Layout, dpi: Dpi| summon_position(cursor, work, layout, dpi.px(16));
    HOVER.set(None);
    PRESS.take();
    unsafe {
        let at = place(&layout, Dpi::for_window(hwnd));
        let _ = update_surface(hwnd, Some(at));
        // Crossing a display boundary can change the native window scale.
        let dpi = Dpi::for_window(hwnd);
        if dpi.px(MICROPHONE) != layout.microphone {
            layout = Layout::new(dpi);
            let at = place(&layout, dpi);
            let _ = update_surface(hwnd, Some(at));
        }
    }
    set_visible(true);
}

fn refresh() {
    if let Some(hwnd) = CONTROL.get() {
        unsafe {
            let _ = InvalidateRect(*hwnd, None, false);
        }
    }
}

struct Disc<'a> {
    bytes: &'a [u8],
    side: usize,
}

impl Disc<'_> {
    fn frame(part: Part, state: DictationState, side: i32) -> Self {
        let scale = if side
            > if part == Part::Menu {
                MENU_ATLAS
            } else {
                MICROPHONE
            } {
            2
        } else {
            1
        };
        let base = if scale == 2 { ATLAS_BYTES_1X } else { 0 };
        let mic = MICROPHONE as usize * scale;
        let menu = MENU_ATLAS as usize * scale;
        let (offset, side) = match (part, state) {
            (Part::Menu, _) => (mic * mic * 3 * 3 * 4, menu),
            (Part::Microphone, DictationState::Ready) => (0, mic),
            (Part::Microphone, DictationState::Recording) => (mic * mic * 3 * 4, mic),
            (Part::Microphone, DictationState::Decoding) => (mic * mic * 6 * 4, mic),
            (Part::Close, _) => unreachable!("close button is drawn separately"),
        };
        let pressed = PRESS.get().is_some_and(|p| p.part == part && !p.moved);
        let frame = if HOVER.get() == Some(part) {
            if pressed {
                2
            } else {
                1
            }
        } else {
            0
        };
        let length = side * side * 4;
        let start = base + offset + frame * length;
        Self {
            bytes: &GLASS[start..start + length],
            side,
        }
    }

    fn draw(&self, dst: &mut [u8], stride: usize, left: i32, top: i32, size: i32) {
        let size = size as usize;
        let start = top as usize * stride + left as usize * 4;
        if size == self.side {
            for (row, pixels) in self.bytes.chunks_exact(size * 4).enumerate() {
                let index = start + row * stride;
                dst[index..index + pixels.len()].copy_from_slice(pixels);
            }
            return;
        }
        let sample = |p| {
            let coordinate = ((p as f32 + 0.5) * self.side as f32 / size as f32 - 0.5)
                .clamp(0.0, (self.side - 1) as f32);
            let lo = coordinate as usize;
            (lo, (lo + 1).min(self.side - 1), coordinate - lo as f32)
        };
        for y in 0..size {
            let (y0, y1, fy) = sample(y);
            for x in 0..size {
                let (x0, x1, fx) = sample(x);
                let dest = start + y * stride + x * 4;
                for channel in 0..4 {
                    let at = |x, y| self.bytes[(y * self.side + x) * 4 + channel] as f32;
                    let upper = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
                    let lower = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
                    dst[dest + channel] = (upper * (1.0 - fy) + lower * fy).round() as u8;
                }
            }
        }
    }
}

fn draw_close(dst: &mut [u8], stride: usize, left: i32, top: i32, size: i32) {
    let radius = size as f32 / 2.0;
    let extent = radius * 0.48;
    let stroke = radius * 0.09;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 + 0.5 - radius).abs();
            let dy = (y as f32 + 0.5 - radius).abs();
            let along = ((dx + dy) / 2.0).min(extent);
            let glyph = (stroke + 0.5 - (dx - along).hypot(dy - along)).clamp(0.0, 1.0);
            let offset = (top + y) as usize * stride + (left + x) as usize * 4;
            // Black premultiplied pixels; no painted disc. Alpha 1 in the
            // existing hit area keeps a layered window's close target usable.
            let hit = u8::from(dx.hypot(dy) <= radius);
            dst[offset..offset + 4].copy_from_slice(&[
                0,
                0,
                0,
                ((255.0 * glyph).round() as u8).max(hit),
            ]);
        }
    }
}

unsafe fn update_surface(hwnd: HWND, at: Option<POINT>) -> Result<()> {
    let layout = Layout::new(Dpi::for_window(hwnd));
    let size = SIZE {
        cx: layout.width(),
        cy: layout.microphone,
    };
    let stride = size.cx as usize * 4;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.cx,
            biHeight: -size.cy,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let bitmap = CreateDIBSection(HDC::default(), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
    let dc = CreateCompatibleDC(HDC::default());
    if dc.is_invalid() {
        let _ = DeleteObject(bitmap);
        return Err(windows::core::Error::from_win32());
    }

    let previous = SelectObject(dc, bitmap);
    let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), stride * size.cy as usize);
    pixels.fill(0);
    let state = crate::gui::dictation_state();
    Disc::frame(Part::Menu, state, layout.menu).draw(
        pixels,
        stride,
        layout.menu_x(),
        layout.menu_y(),
        layout.menu,
    );
    Disc::frame(Part::Microphone, state, layout.microphone).draw(
        pixels,
        stride,
        layout.microphone_x(),
        0,
        layout.microphone,
    );
    draw_close(
        pixels,
        stride,
        layout.close_x(),
        layout.close_y(),
        layout.close,
    );
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    let origin = POINT::default();
    let result = UpdateLayeredWindow(
        hwnd,
        HDC::default(),
        at.as_ref().map(std::ptr::from_ref),
        Some(&size),
        dc,
        Some(&origin),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
    let _ = SelectObject(dc, previous);
    let _ = DeleteDC(dc);
    let _ = DeleteObject(bitmap);
    result
}

unsafe fn pointer(hwnd: HWND, location: LPARAM) -> (POINT, RECT) {
    let mut cursor = POINT {
        x: location.0 as i16 as i32,
        y: (location.0 >> 16) as i16 as i32,
    };
    let _ = ClientToScreen(hwnd, &mut cursor);
    let mut rect = RECT::default();
    let _ = GetWindowRect(hwnd, &mut rect);
    (cursor, rect)
}

fn part_at(hwnd: HWND, cursor: POINT, rect: RECT) -> Option<Part> {
    Layout::new(Dpi::for_window(hwnd)).part(POINT {
        x: cursor.x - rect.left,
        y: cursor.y - rect.top,
    })
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut paint);
            let _ = EndPaint(hwnd, &paint);
            let _ = update_surface(hwnd, None);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = *(lparam.0 as *const RECT);
            let layout = Layout::new(Dpi::for_window(hwnd));
            let at = ui_theme::fit(
                POINT {
                    x: suggested.left,
                    y: suggested.top,
                },
                layout.width(),
                layout.microphone,
                ui_theme::work_area(POINT {
                    x: suggested.left,
                    y: suggested.top,
                }),
            );
            let _ = update_surface(hwnd, Some(at));
            LRESULT(0)
        }
        WM_DICTATION_CHANGED => {
            activity();
            refresh();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == AUTO_HIDE_TIMER => {
            if HIDE_AT
                .get()
                .is_some_and(|deadline| Instant::now() >= deadline)
            {
                if idle() {
                    set_visible(false);
                } else {
                    activity();
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            crate::gui::show_controls_menu(menu_anchor());
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (cursor, rect) = pointer(hwnd, lparam);
            if let Some(part) = part_at(hwnd, cursor, rect) {
                PRESS.set(Some(Press {
                    part,
                    cursor,
                    origin: POINT {
                        x: rect.left,
                        y: rect.top,
                    },
                    moved: false,
                }));
                HOVER.set(Some(part));
                let _ = SetCapture(hwnd);
                activity();
                refresh();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            ui_theme::track_leave(hwnd);
            let (cursor, rect) = pointer(hwnd, lparam);
            if let Some(mut press) = PRESS.get() {
                let dx = cursor.x - press.cursor.x;
                let dy = cursor.y - press.cursor.y;
                let dpi = Dpi::for_window(hwnd);
                if press.moved || dx.abs() > dpi.px(3) || dy.abs() > dpi.px(3) {
                    press.moved = true;
                    PRESS.set(Some(press));
                }
                if press.moved && press.part != Part::Close {
                    let layout = Layout::new(dpi);
                    let at = ui_theme::fit(
                        POINT {
                            x: press.origin.x + dx,
                            y: press.origin.y + dy,
                        },
                        layout.width(),
                        layout.microphone,
                        ui_theme::work_area(cursor),
                    );
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        at.x,
                        at.y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            let hovered = part_at(hwnd, cursor, rect);
            if HOVER.replace(hovered) != hovered {
                activity();
                refresh();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let press = PRESS.take();
            let _ = ReleaseCapture();
            let (cursor, rect) = pointer(hwnd, lparam);
            let hovered = part_at(hwnd, cursor, rect);
            HOVER.set(hovered);
            activity();
            refresh();
            match press
                .filter(|p| !p.moved && Some(p.part) == hovered)
                .map(|p| p.part)
            {
                Some(Part::Microphone) => crate::gui::toggle_dictation(),
                Some(Part::Menu) => crate::gui::show_controls_menu(menu_anchor()),
                Some(Part::Close) => set_visible(false),
                None => {}
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE | WM_CAPTURECHANGED => {
            if msg == WM_CAPTURECHANGED {
                PRESS.take();
            }
            HOVER.set(None);
            activity();
            refresh();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summon_centers_mic_above_cursor_and_uses_below_near_top() {
        let work = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        for dpi in [96, 120, 144, 192, 288] {
            let dpi = Dpi::new(dpi);
            let layout = Layout::new(dpi);
            let gap = dpi.px(16);
            let cursor = POINT { x: -960, y: 500 };
            let at = summon_position(cursor, work, &layout, gap);
            assert_eq!(
                at.x + layout.microphone_x() + layout.microphone / 2,
                cursor.x
            );
            assert_eq!(at.y + layout.microphone + gap, cursor.y);
            let top = summon_position(POINT { x: -960, y: 1 }, work, &layout, gap);
            assert_eq!(top.y, 1 + gap);
            for x in [work.left, work.right - 1] {
                let edge = summon_position(POINT { x, y: 500 }, work, &layout, gap);
                assert!(edge.x >= work.left && edge.x + layout.width() <= work.right);
            }
        }
    }

    #[test]
    fn close_is_black_without_a_visible_disc() {
        for size in [18, 23, 27, 36, 54] {
            let n = size as usize;
            let mut pixels = vec![0; n * n * 4];
            draw_close(&mut pixels, n * 4, 0, 0, size);
            assert!(pixels.chunks_exact(4).all(|p| p[..3] == [0, 0, 0]));
            assert!(pixels[(n / 2 * n + n / 2) * 4 + 3] > 220);
            assert!(pixels[(n / 2 * n + 2) * 4 + 3] <= 1);
            assert_eq!(pixels[3], 0);
        }
    }

    #[test]
    fn stacked_controls_keep_distinct_hit_targets_at_scaled_sizes() {
        let standard = Layout::new(Dpi::new(96));
        assert_eq!((standard.width(), standard.microphone), (74, 48));
        for dpi in [96, 120, 144, 192, 288] {
            let layout = Layout::new(Dpi::new(dpi));
            assert!(layout.menu_y() >= 0);
            assert!(layout.close_y() + layout.close <= layout.microphone);
            for menu_left in [true, false] {
                MENU_LEFT.set(menu_left);
                let side_x = layout.menu_x() + layout.menu / 2;
                assert!(matches!(
                    layout.part(POINT {
                        x: side_x,
                        y: layout.menu_y() + layout.menu / 2
                    }),
                    Some(Part::Menu)
                ));
                assert!(matches!(
                    layout.part(POINT {
                        x: side_x,
                        y: layout.close_y() + layout.close / 2
                    }),
                    Some(Part::Close)
                ));
                assert!(layout
                    .part(POINT {
                        x: side_x,
                        y: layout.close_y() - 1
                    })
                    .is_none());
                assert!(matches!(
                    layout.part(POINT {
                        x: layout.microphone_x() + layout.microphone / 2,
                        y: layout.microphone / 2
                    }),
                    Some(Part::Microphone)
                ));
            }
        }
    }
}
