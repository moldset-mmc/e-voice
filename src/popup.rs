use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, LoadCursorW, LoadIconW, RegisterClassW, SetForegroundWindow,
    SetWindowPos, SetWindowTextW, ShowWindow, WNDCLASSW, WINDOW_EX_STYLE, WINDOW_STYLE,
    CW_USEDEFAULT, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_LEFT, ES_MULTILINE, ES_READONLY,
    IDC_ARROW, IDI_APPLICATION, SW_HIDE, SW_SHOW, SWP_NOZORDER, WM_CLOSE, WM_SIZE, WS_CHILD,
    WS_HSCROLL, WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

static POPUP_HWND: OnceLock<HWND> = OnceLock::new();
static EDIT_HWND: OnceLock<HWND> = OnceLock::new();

/// Показывает окно с распознанным текстом (создаёт его при первом вызове).
/// Текст помещается в системный EDIT — его можно выделить и скопировать (Ctrl+C).
pub fn show(text: &str) {
    let hwnd = ensure_popup();
    if hwnd.0 == 0 {
        return;
    }
    unsafe {
        if let Some(edit) = EDIT_HWND.get() {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = SetWindowTextW(*edit, PCWSTR(wide.as_ptr()));
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

fn ensure_popup() -> HWND {
    if let Some(hwnd) = POPUP_HWND.get() {
        return *hwnd;
    }
    unsafe {
        let hinstance = HINSTANCE(GetModuleHandleW(None).expect("hmodule").0);
        let class = w!("EVoicePopup");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(popup_wnd_proc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("EVoice — результат"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            560,
            340,
            None,
            None,
            hinstance,
            None,
        );
        if hwnd.0 == 0 {
            return hwnd;
        }

        let edit = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            PCWSTR::null(),
            edit_style(),
            0,
            0,
            0,
            0,
            hwnd,
            None,
            hinstance,
            None,
        );

        let _ = POPUP_HWND.set(hwnd);
        let _ = EDIT_HWND.set(edit);
        hwnd
    }
}

fn edit_style() -> WINDOW_STYLE {
    WINDOW_STYLE(
        WS_CHILD.0
            | WS_VISIBLE.0
            | WS_VSCROLL.0
            | WS_HSCROLL.0
            | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | ES_AUTOHSCROLL | ES_LEFT) as u32,
    )
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SIZE => {
            let w = (lparam.0 as u32 & 0xFFFF) as i32;
            let h = ((lparam.0 as u32 >> 16) & 0xFFFF) as i32;
            if let Some(edit) = EDIT_HWND.get() {
                let _ = SetWindowPos(*edit, None, 0, 0, w, h, SWP_NOZORDER);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
