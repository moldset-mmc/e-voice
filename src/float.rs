use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateEllipticRgn, CreateSolidBrush, DeleteObject, EndPaint, FillRect,
    GetStockObject, InvalidateRect, SetWindowRgn, HBRUSH, PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetSystemMetrics, GetWindowRect, LoadCursorW,
    RegisterClassW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, IDC_HAND, LWA_ALPHA,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNOACTIVATE,
    WINDOW_EX_STYLE, WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

const FLOAT_SIZE: i32 = 44;
static CONTROL: OnceLock<HWND> = OnceLock::new();

static DOWN: AtomicBool = AtomicBool::new(false);
static MOVED: AtomicBool = AtomicBool::new(false);
static OFFSET: Mutex<(i32, i32)> = Mutex::new((0, 0));
static START_POS: Mutex<(i32, i32)> = Mutex::new((0, 0));

/// Создаёт и показывает плавающую кнопку: клик — диктовка, перетаскивание — перемещение.
/// WS_EX_NOACTIVATE не отнимает фокус у приложения пользователя, поэтому целевое окно
/// для вставки текста остаётся корректным.
pub fn create(hinstance: HINSTANCE) -> HWND {
    unsafe {
        let class = w!("EVoiceFloat");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(float_wnd_proc),
            hInstance: hinstance,
            hIcon: crate::branding::window_icon(hinstance),
            hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(
                WS_EX_LAYERED.0 | WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0,
            ),
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            FLOAT_SIZE,
            FLOAT_SIZE,
            None,
            None,
            hinstance,
            None,
        );
        if hwnd.0 == 0 {
            return hwnd;
        }

        let _ = CONTROL.set(hwnd);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 245, LWA_ALPHA);

        // Круглая форма кнопки (акрил поверх полупрозрачного круга).
        let rgn = CreateEllipticRgn(0, 0, FLOAT_SIZE + 1, FLOAT_SIZE + 1);
        let _ = SetWindowRgn(hwnd, rgn, true);

        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let x = sw - FLOAT_SIZE - 24;
        let y = sh - FLOAT_SIZE - 80;
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            FLOAT_SIZE,
            FLOAT_SIZE,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        hwnd
    }
}

pub(crate) fn refresh() {
    if let Some(hwnd) = CONTROL.get() {
        let _ = unsafe { InvalidateRect(*hwnd, None, false) };
    }
}

unsafe fn paint(hwnd: HWND) {
    use crate::gui::DictationState;

    let (color, glyph): (u32, &[(i32, i32, i32, i32)]) = match crate::gui::dictation_state() {
        DictationState::Ready => (
            0x00_C8_78_28,
            &[
                (18, 11, 26, 25),
                (14, 19, 16, 27),
                (28, 19, 30, 27),
                (16, 27, 28, 29),
                (21, 29, 23, 33),
                (18, 33, 26, 35),
            ],
        ),
        DictationState::Recording => (0x00_41_42_C4, &[(16, 16, 28, 28)]),
        DictationState::Decoding => (
            0x00_81_5A_2F,
            &[(11, 20, 15, 24), (20, 20, 24, 24), (29, 20, 33, 24)],
        ),
    };
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut paint);
    let background = CreateSolidBrush(COLORREF(color));
    let bounds = RECT {
        right: FLOAT_SIZE,
        bottom: FLOAT_SIZE,
        ..Default::default()
    };
    let _ = FillRect(dc, &bounds, background);
    let _ = DeleteObject(background);
    let white = HBRUSH(GetStockObject(WHITE_BRUSH).0);
    for &(left, top, right, bottom) in glyph {
        let _ = FillRect(
            dc,
            &RECT {
                left,
                top,
                right,
                bottom,
            },
            white,
        );
    }
    let _ = EndPaint(hwnd, &paint);
}

unsafe extern "system" fn float_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            crate::gui::show_controls_menu();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let mut rect = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rect);
            *OFFSET.lock().expect("offset") = (pt.x - rect.left, pt.y - rect.top);
            *START_POS.lock().expect("start") = (rect.left, rect.top);
            DOWN.store(true, Ordering::SeqCst);
            MOVED.store(false, Ordering::SeqCst);
            let _ = SetCapture(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if DOWN.load(Ordering::SeqCst) {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let (dx, dy) = *OFFSET.lock().expect("offset");
                let nx = pt.x - dx;
                let ny = pt.y - dy;
                // Сравниваем с начальной позицией нажатия, а не с уже перемещённым окном.
                let (sx, sy) = *START_POS.lock().expect("start");
                if (nx - sx).abs() > 3 || (ny - sy).abs() > 3 {
                    MOVED.store(true, Ordering::SeqCst);
                }
                if MOVED.load(Ordering::SeqCst) {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        nx,
                        ny,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let clicked = DOWN.swap(false, Ordering::SeqCst) && !MOVED.load(Ordering::SeqCst);
            let _ = ReleaseCapture();
            if clicked {
                crate::gui::toggle_dictation();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            DOWN.store(false, Ordering::SeqCst);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
