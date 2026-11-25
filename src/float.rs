use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateEllipticRgn, CreateSolidBrush, DeleteObject, InvalidateRect, SetWindowRgn, HGDIOBJ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetSystemMetrics, GetWindowRect, LoadCursorW,
    PostMessageW, RegisterClassW, SetClassLongPtrW, SetLayeredWindowAttributes, SetWindowPos,
    ShowWindow, GCLP_HBRBACKGROUND, IDC_ARROW, LWA_ALPHA, SET_WINDOW_POS_FLAGS, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, WINDOW_EX_STYLE, WM_COMMAND, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const FLOAT_SIZE: i32 = 44;
const FLOAT_COLOR: u32 = 0x00_C8_78_28; // COLORREF (BGR): стальной синий
const FLOAT_COLOR_RECORDING: u32 = 0x00_00_00_D0; // COLORREF (BGR): красный — идёт запись

static DOWN: AtomicBool = AtomicBool::new(false);
static MOVED: AtomicBool = AtomicBool::new(false);
static OFFSET: Mutex<(i32, i32)> = Mutex::new((0, 0));
static START_POS: Mutex<(i32, i32)> = Mutex::new((0, 0));
static CURRENT_HWND: AtomicIsize = AtomicIsize::new(0);
static BG_BRUSH: AtomicIsize = AtomicIsize::new(0);

/// Переключает цвет кнопки: красный во время записи, синий в покое.
pub fn set_recording(on: bool) {
    let h = CURRENT_HWND.load(Ordering::SeqCst);
    if h == 0 {
        return;
    }
    let color = if on {
        FLOAT_COLOR_RECORDING
    } else {
        FLOAT_COLOR
    };
    unsafe {
        let brush = CreateSolidBrush(COLORREF(color));
        let old = BG_BRUSH.swap(brush.0 as isize, Ordering::SeqCst);
        let hwnd = HWND(h);
        // hbrBackground — это поле класса окна; меняем кисть класса (окно одно).
        let _ = SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, brush.0 as isize);
        let _ = InvalidateRect(hwnd, None, true);
        if old != 0 {
            let _ = DeleteObject(HGDIOBJ(old));
        }
    }
}

/// Создаёт и показывает плавающую кнопку: клик — диктовка, перетаскивание — перемещение.
/// WS_EX_NOACTIVATE не отнимает фокус у приложения пользователя, поэтому целевое окно
/// для вставки текста остаётся корректным.
pub fn create(hinstance: HINSTANCE) -> HWND {
    unsafe {
        let class = w!("EVoiceFloat");
        let brush = CreateSolidBrush(COLORREF(FLOAT_COLOR));
        let wc = WNDCLASSW {
            lpfnWndProc: Some(float_wnd_proc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: brush,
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
        CURRENT_HWND.store(hwnd.0, Ordering::SeqCst);
        BG_BRUSH.store(brush.0 as isize, Ordering::SeqCst);

        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 210, LWA_ALPHA);

        // Круглая форма кнопки (акрил поверх полупрозрачного круга).
        let rgn = CreateEllipticRgn(0, 0, FLOAT_SIZE + 1, FLOAT_SIZE + 1);
        let _ = SetWindowRgn(hwnd, rgn, true);

        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let x = sw - FLOAT_SIZE - 24;
        let y = sh - FLOAT_SIZE - 80;
        let _ = SetWindowPos(hwnd, None, x, y, FLOAT_SIZE, FLOAT_SIZE, SWP_NOZORDER);
        let _ = ShowWindow(hwnd, SW_SHOW);
        hwnd
    }
}

unsafe extern "system" fn float_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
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
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    nx,
                    ny,
                    0,
                    0,
                    SET_WINDOW_POS_FLAGS(SWP_NOSIZE.0 | SWP_NOZORDER.0),
                );
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            if DOWN.load(Ordering::SeqCst) {
                DOWN.store(false, Ordering::SeqCst);
                if !MOVED.load(Ordering::SeqCst) {
                    crate::gui::toggle_dictation();
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            // Правый клик — меню (настройки, установка, выход) даже без иконки в трее.
            let _ = ReleaseCapture();
            crate::gui::show_float_menu(hwnd);
            LRESULT(0)
        }
        WM_COMMAND => {
            // Пункт меню кнопки обрабатывает окно трея (там вся логика).
            if let Some(tray) = crate::gui::tray_hwnd() {
                let _ = PostMessageW(tray, WM_COMMAND, wparam, lparam);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
