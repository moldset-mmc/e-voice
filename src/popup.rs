use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, GetStockObject, ScreenToClient, SetBkMode, SetTextColor, SetWindowRgn, HDC,
    NULL_BRUSH, TRANSPARENT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetDlgItem, GetSystemMetrics, GetWindowTextLengthW,
    GetWindowTextW, LoadCursorW, MessageBoxW, RegisterClassW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, BN_CLICKED, BS_PUSHBUTTON, ES_AUTOHSCROLL, ES_AUTOVSCROLL,
    ES_MULTILINE, ES_READONLY, HMENU, HTCAPTION, IDC_ARROW, MB_ICONERROR, MB_OK, MESSAGEBOX_STYLE,
    SET_WINDOW_POS_FLAGS, SM_CXSCREEN, SM_CYSCREEN, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_NCHITTEST, WNDCLASSW,
    WS_CHILD, WS_HSCROLL, WS_POPUP, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::glass;

const WIN_W: i32 = 560;
const WIN_H: i32 = 360;
const CORNER_RADIUS: i32 = 16;
const DRAG_STRIP: i32 = 12;
const TEXT_COLOR: u32 = 0x00_2F_26_17; // тёмный #17262F

const ID_COPY: i32 = 301;
const ID_CLOSE: i32 = 302;

static POPUP_HWND: OnceLock<HWND> = OnceLock::new();
static EDIT_HWND: OnceLock<HWND> = OnceLock::new();

/// Показывает стеклянное окно с распознанным текстом.
pub fn show(text: &str) {
    display(text, "Последний результат", true);
}

pub fn show_for_copy(text: &str) {
    display(
        text,
        "Проверьте поле перед ручной вставкой. Фразу можно скопировать.",
        true,
    );
}

pub fn show_notice(message: &str) {
    display(message, "Сообщение EVoice", false);
}

fn display(text: &str, heading: &str, can_copy: bool) {
    let hwnd = ensure_popup();
    if hwnd.0 == 0 {
        return;
    }
    unsafe {
        set_text(GetDlgItem(hwnd, ID_HEADING), heading);
        let _ = ShowWindow(
            GetDlgItem(hwnd, ID_COPY),
            if can_copy { SW_SHOW } else { SW_HIDE },
        );
        if let Some(edit) = EDIT_HWND.get() {
            set_text(*edit, text);
        }
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let _ = SetWindowPos(
            hwnd,
            None,
            (sw - WIN_W) / 2,
            (sh - WIN_H) / 2,
            0,
            0,
            SET_WINDOW_POS_FLAGS(SWP_NOSIZE.0 | SWP_NOZORDER.0),
        );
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
            hIcon: crate::branding::window_icon(hinstance),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default() // NULL-фон — стекло показывает акрил
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("EVoice — результат"),
            WS_POPUP,
            0,
            0,
            WIN_W,
            WIN_H,
            None,
            None,
            hinstance,
            None,
        );
        if hwnd.0 == 0 {
            return hwnd;
        }

        // Скруглённые углы + акрил; при неудаче акрила — мягкая полупрозрачность.
        let rgn = CreateRoundRectRgn(
            0,
            0,
            WIN_W + 1,
            WIN_H + 1,
            2 * CORNER_RADIUS,
            2 * CORNER_RADIUS,
        );
        let _ = SetWindowRgn(hwnd, rgn, true);
        if !glass::apply_acrylic(hwnd) {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetLayeredWindowAttributes(
                hwnd,
                COLORREF(0),
                232,
                windows::Win32::UI::WindowsAndMessaging::LWA_ALPHA,
            );
        }

        create_child(
            hinstance,
            hwnd,
            w!("STATIC"),
            PCWSTR::null(),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0),
            12,
            13,
            WIN_W - 24,
            24,
            ID_HEADING,
        );
        let edit = create_child(
            hinstance,
            hwnd,
            w!("EDIT"),
            PCWSTR::null(),
            edit_style(),
            12,
            42,
            WIN_W - 24,
            WIN_H - 100,
            ID_EDIT,
        );
        create_child(
            hinstance,
            hwnd,
            w!("BUTTON"),
            w!("Копировать"),
            button_style(),
            WIN_W - 220,
            WIN_H - 44,
            100,
            28,
            ID_COPY,
        );
        create_child(
            hinstance,
            hwnd,
            w!("BUTTON"),
            w!("Закрыть"),
            button_style(),
            WIN_W - 112,
            WIN_H - 44,
            100,
            28,
            ID_CLOSE,
        );

        let _ = POPUP_HWND.set(hwnd);
        let _ = EDIT_HWND.set(edit);
        hwnd
    }
}

const ID_EDIT: i32 = 300;
const ID_HEADING: i32 = 303;

#[allow(clippy::too_many_arguments)]
unsafe fn create_child(
    hinstance: HINSTANCE,
    parent: HWND,
    class: PCWSTR,
    text: PCWSTR,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
) -> HWND {
    CreateWindowExW(
        WINDOW_EX_STYLE::default(),
        class,
        text,
        style,
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as isize),
        hinstance,
        None,
    )
}

fn edit_style() -> WINDOW_STYLE {
    WINDOW_STYLE(
        WS_CHILD.0
            | WS_VISIBLE.0
            | WS_VSCROLL.0
            | WS_HSCROLL.0
            | WS_TABSTOP.0
            | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | ES_AUTOHSCROLL) as u32,
    )
}

fn button_style() -> WINDOW_STYLE {
    WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_PUSHBUTTON as u32)
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            let x = (lparam.0 as u16) as i16 as i32;
            let y = ((lparam.0 as u32 >> 16) as u16) as i16 as i32;
            let mut pt = windows::Win32::Foundation::POINT { x, y };
            let _ = ScreenToClient(hwnd, &mut pt);
            if pt.y < DRAG_STRIP {
                LRESULT(HTCAPTION as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as isize);
            let _ = SetBkMode(hdc, TRANSPARENT);
            let _ = SetTextColor(hdc, COLORREF(TEXT_COLOR));
            let brush = GetStockObject(NULL_BRUSH);
            LRESULT(brush.0)
        }
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let id = (wparam.0 & 0xFFFF) as i32;
            if code == BN_CLICKED {
                match id {
                    ID_COPY => {
                        if let Some(edit) = EDIT_HWND.get() {
                            let text = read_edit(*edit);
                            if !text.is_empty() {
                                copy_to_clipboard(hwnd, &text);
                            }
                        }
                    }
                    ID_CLOSE => {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    _ => {}
                }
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

unsafe fn read_edit(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let n = GetWindowTextW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..n as usize])
}

unsafe fn set_text(hwnd: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
}

unsafe fn copy_to_clipboard(owner: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    let Ok(hglobal) = GlobalAlloc(GHND, bytes) else {
        show_status(owner, "Не удалось выделить память для копирования.", true);
        return;
    };
    let ptr = GlobalLock(hglobal);
    if ptr.is_null() {
        let _ = GlobalFree(hglobal);
        show_status(owner, "Не удалось скопировать текст.", true);
        return;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, bytes);
    let _ = GlobalUnlock(hglobal);

    if OpenClipboard(owner).is_err() {
        let _ = GlobalFree(hglobal);
        show_status(
            owner,
            "Буфер обмена занят другой программой. Повторите копирование.",
            true,
        );
        return;
    }
    if EmptyClipboard().is_err() {
        let _ = CloseClipboard();
        let _ = GlobalFree(hglobal);
        show_status(owner, "Не удалось подготовить буфер обмена.", true);
        return;
    }
    if SetClipboardData(13, HANDLE(hglobal.0 as isize)).is_err() {
        let _ = GlobalFree(hglobal);
        let _ = CloseClipboard();
        show_status(owner, "Не удалось записать текст в буфер обмена.", true);
        return;
    }
    let _ = CloseClipboard();
}

unsafe fn show_status(owner: HWND, text: &str, error: bool) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let flags = if error {
        MESSAGEBOX_STYLE(MB_OK.0 | MB_ICONERROR.0)
    } else {
        MESSAGEBOX_STYLE(MB_OK.0)
    };
    let _ = MessageBoxW(owner, PCWSTR(wide.as_ptr()), w!("EVoice"), flags);
}
