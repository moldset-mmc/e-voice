use std::cell::Cell;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DrawTextW, GetDC, GetTextMetricsW, ReleaseDC, ScreenToClient, SelectObject, DT_CALCRECT,
    DT_NOPREFIX, TEXTMETRICW,
};
use windows::Win32::UI::Controls::{ShowScrollBar, DRAWITEMSTRUCT, EM_GETLINECOUNT};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetDlgItem, GetWindowTextLengthW,
    GetWindowTextW, IsDialogMessageW, IsWindowVisible, LoadCursorW, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow, BN_CLICKED, HTCAPTION,
    IDC_ARROW, MSG, SB_VERT, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE,
    WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM,
    WM_ERASEBKGND, WM_KEYDOWN, WM_NCHITTEST, WM_PAINT, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::ui_theme::{self, Button, Control, Dpi, Font, Tone};

const ID_TEXT: i32 = 300;
const ID_COPY: i32 = 301;
const ID_CLOSE: i32 = 302;
const ID_HEADING: i32 = 303;
const ID_STATUS: i32 = 304;
const TOP: i32 = 54;
static POPUP: OnceLock<HWND> = OnceLock::new();

#[derive(Clone, Copy)]
struct Layout {
    width: i32,
    text_height: i32,
    can_copy: bool,
    scroll: bool,
}

thread_local! {
    static LAYOUT: Cell<Option<Layout>> = const { Cell::new(None) };
}

pub fn show(text: &str) {
    display(text, "Последний текст", true);
}

pub fn show_fallback(text: &str, in_clipboard: bool) {
    let heading = if in_clipboard {
        "Текст скопирован"
    } else {
        "Скопируйте фразу"
    };
    display(text, heading, true);
}

pub fn show_notice(text: &str) {
    display(text, "E Voice", false);
}

fn display(text: &str, heading: &str, can_copy: bool) {
    unsafe {
        let Some(hwnd) = window() else {
            return;
        };
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Move a hidden window to the correct monitor before measuring its DPI.
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = SetWindowPos(
                hwnd,
                None,
                cursor.x,
                cursor.y,
                1,
                1,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        let work = ui_theme::work_area(cursor);
        let layout = measure(hwnd, text, work, can_copy);
        let dpi = Dpi::for_window(hwnd);
        let (width, height) = (dpi.px(layout.width), dpi.px(height(layout)));
        let centered = POINT {
            x: (work.left + work.right - width) / 2,
            y: (work.top + work.bottom - height) / 2,
        };
        position(hwnd, centered, layout);
        set_text(GetDlgItem(hwnd, ID_HEADING), heading);
        set_text(GetDlgItem(hwnd, ID_STATUS), "");
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
}

unsafe fn window() -> Option<HWND> {
    if let Some(&existing) = POPUP.get() {
        return Some(existing);
    }
    let instance = crate::branding::instance().ok()?;
    let class = w!("EVoicePopup");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hIcon: crate::branding::window_icon(instance),
        lpszClassName: class,
        ..Default::default()
    });
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0),
        class,
        w!("E Voice — Результат"),
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        1,
        1,
        None,
        None,
        instance,
        None,
    );
    if hwnd.0 == 0 {
        return None;
    }
    ui_theme::style_panel(hwnd, 242);
    let _ = POPUP.set(hwnd);
    Some(hwnd)
}

unsafe fn measure(hwnd: HWND, text: &str, work: RECT, can_copy: bool) -> Layout {
    let dpi = Dpi::for_window(hwnd);
    let available_width = dpi.dips(work.right - work.left).saturating_sub(24).max(220);
    let max_width = available_width.min(520);
    let min_width = max_width.min(310);
    let dc = GetDC(hwnd);
    let previous = SelectObject(dc, ui_theme::font(dpi, Font::Body));
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut bounds = RECT {
        left: 0,
        top: 0,
        right: dpi.px(max_width - 50),
        bottom: 0,
    };
    let _ = DrawTextW(dc, &mut wide, &mut bounds, DT_CALCRECT | DT_NOPREFIX);
    let width = (dpi.dips(bounds.right) + 72).clamp(min_width, max_width);
    let mut metrics = TEXTMETRICW::default();
    let _ = GetTextMetricsW(dc, &mut metrics);
    let _ = SelectObject(dc, previous);
    let _ = ReleaseDC(hwnd, dc);

    let limit = (dpi.dips(work.bottom - work.top) / 2).clamp(70, 330);
    let preview = place_preview(hwnd, width, limit);
    let _ = ShowScrollBar(preview, SB_VERT, false);
    set_text(preview, text);
    // The native edit control wraps using its own margins and word-break rules.
    let lines = SendMessageW(preview, EM_GETLINECOUNT, WPARAM(0), LPARAM(0))
        .0
        .max(1) as i32;
    let line_height = metrics.tmHeight.max(dpi.px(17));
    let requested = (dpi.dips(lines * line_height) + 20).max(38);
    Layout {
        width,
        text_height: requested.min(limit),
        can_copy,
        scroll: requested > limit,
    }
}

fn height(layout: Layout) -> i32 {
    TOP + layout.text_height + 59
}

unsafe fn place_preview(hwnd: HWND, width: i32, height: i32) -> HWND {
    ui_theme::place_control(
        hwnd,
        ID_TEXT,
        [23, TOP + 8, width - 46, height - 12],
        w!(""),
        Control::ScrollingPreview,
        GetDlgItem(hwnd, ID_TEXT),
    )
}

unsafe fn position(hwnd: HWND, at: POINT, layout: Layout) {
    LAYOUT.set(Some(layout));
    let dpi = Dpi::for_window(hwnd);
    let (width, height) = (dpi.px(layout.width), dpi.px(height(layout)));
    let at = ui_theme::fit(at, width, height, ui_theme::work_area(at));
    let _ = SetWindowPos(
        hwnd,
        None,
        at.x,
        at.y,
        width,
        height,
        SWP_NOACTIVATE | SWP_NOZORDER,
    );
    ui_theme::reshape(hwnd, width, height);
    let preview = place_preview(hwnd, layout.width, layout.text_height);
    let _ = ShowScrollBar(preview, SB_VERT, layout.scroll);
    let footer = TOP + layout.text_height + 12;
    for (id, rect, label, kind) in [
        (
            ID_HEADING,
            [20, 15, layout.width - 40, 29],
            w!(""),
            Control::Label(Font::Title),
        ),
        (
            ID_STATUS,
            [20, footer + 7, layout.width - 227, 26],
            w!(""),
            Control::Label(Font::Hint),
        ),
        (
            ID_COPY,
            [layout.width - 199, footer, 94, 31],
            w!("Копировать"),
            Control::Button,
        ),
        (
            ID_CLOSE,
            [layout.width - 101, footer, 81, 31],
            w!("Закрыть"),
            Control::Button,
        ),
    ] {
        let child = ui_theme::place_control(hwnd, id, rect, label, kind, GetDlgItem(hwnd, id));
        if id == ID_COPY {
            let _ = ShowWindow(child, if layout.can_copy { SW_SHOW } else { SW_HIDE });
        }
    }
}

pub unsafe fn handle_message(msg: &MSG) -> bool {
    let Some(&hwnd) = POPUP.get() else {
        return false;
    };
    if !IsWindowVisible(hwnd).as_bool() || !ui_theme::contains(hwnd, msg.hwnd) {
        return false;
    }
    if msg.message == WM_KEYDOWN && msg.wParam.0 as u16 == VK_ESCAPE.0 {
        let _ = ShowWindow(hwnd, SW_HIDE);
        return true;
    }
    IsDialogMessageW(hwnd, msg).as_bool()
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
            if let Some(l) = LAYOUT.get() {
                ui_theme::paint_panel(hwnd, &[[18, TOP, l.width - 36, l.text_height]], None, None);
            } else {
                ui_theme::paint_panel(hwnd, &[], None, None);
            }
            LRESULT(0)
        }
        WM_DRAWITEM => {
            let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
            ui_theme::draw_button(
                item,
                if item.CtlID as i32 == ID_COPY {
                    Button::Primary
                } else {
                    Button::Secondary
                },
                false,
            );
            LRESULT(1)
        }
        WM_CTLCOLOREDIT => ui_theme::edit_color(wparam),
        WM_CTLCOLORSTATIC => {
            let child = HWND(lparam.0);
            if child == GetDlgItem(hwnd, ID_TEXT) {
                ui_theme::edit_color(wparam)
            } else {
                ui_theme::label_color(
                    wparam,
                    if child == GetDlgItem(hwnd, ID_STATUS) {
                        Tone::Muted
                    } else {
                        Tone::Body
                    },
                )
            }
        }
        WM_DPICHANGED if IsWindowVisible(hwnd).as_bool() => {
            if let Some(l) = LAYOUT.get() {
                let suggested = *(lparam.0 as *const RECT);
                let at = POINT {
                    x: suggested.left,
                    y: suggested.top,
                };
                let text = read_text(GetDlgItem(hwnd, ID_TEXT));
                position(
                    hwnd,
                    at,
                    measure(hwnd, &text, ui_theme::work_area(at), l.can_copy),
                );
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let mut point = POINT {
                x: lparam.0 as i16 as i32,
                y: (lparam.0 >> 16) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut point);
            if (0..Dpi::for_window(hwnd).px(TOP)).contains(&point.y) {
                LRESULT(HTCAPTION as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_COMMAND if ((wparam.0 >> 16) & 0xffff) as u32 == BN_CLICKED => {
            match (wparam.0 & 0xffff) as i32 {
                ID_COPY => {
                    let text = read_text(GetDlgItem(hwnd, ID_TEXT));
                    let status = if crate::clipboard::copy(hwnd, &text).is_ok() {
                        "Скопировано"
                    } else {
                        "Буфер занят"
                    };
                    set_text(GetDlgItem(hwnd, ID_STATUS), status);
                }
                ID_CLOSE => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                _ => {}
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

unsafe fn read_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd).max(0) as usize;
    let mut text = vec![0; len + 1];
    let n = GetWindowTextW(hwnd, &mut text).max(0) as usize;
    String::from_utf16_lossy(&text[..n])
}

unsafe fn set_text(hwnd: HWND, text: &str) {
    let utf16: Vec<_> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = SetWindowTextW(hwnd, PCWSTR(utf16.as_ptr()));
}
