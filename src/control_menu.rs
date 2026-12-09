use std::cell::Cell;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, SetFocus, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetDlgCtrlID, GetDlgItem,
    GetForegroundWindow, GetNextDlgTabItem, IsDialogMessageW, IsWindow, LoadCursorW,
    RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, BN_CLICKED,
    HWND_TOPMOST, IDC_ARROW, MSG, SWP_NOACTIVATE, SW_HIDE, SW_SHOW, WA_INACTIVE, WINDOW_EX_STYLE,
    WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_ERASEBKGND, WM_KEYDOWN,
    WM_PAINT, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::gui::{
    DictationState, ID_DICTATE, ID_EXIT, ID_HOTKEY_SETTINGS, ID_INSTALL, ID_SETTINGS, ID_SHOW_TEXT,
    ID_TOGGLE_FLOAT, ID_TRIPLE_CLICK,
};
use crate::ui_theme::{self, Button, Control, Dpi, Font, Tone};

const WIDTH: i32 = 268;
const ID_TITLE: i32 = 1100;
const ID_HINT: i32 = 1101;

#[derive(Clone, Copy)]
struct Menu {
    window: HWND,
    previous: HWND,
}

thread_local! {
    static OPEN: Cell<Option<Menu>> = const { Cell::new(None) };
}

pub(crate) fn is_open() -> bool {
    OPEN.get().is_some()
}

pub(crate) fn close() {
    unsafe { dismiss(true) }
}

pub unsafe fn show(
    owner: HWND,
    anchor: Option<RECT>,
    allow_float_toggle: bool,
    hotkey_available: bool,
) -> bool {
    if OPEN.get().is_some() {
        dismiss(true);
        return true;
    }
    let Ok(instance) = crate::branding::instance() else {
        return false;
    };
    let class = w!("EVoiceMenu");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        lpszClassName: class,
        ..Default::default()
    });
    let mut cursor = POINT::default();
    let _ = GetCursorPos(&mut cursor);
    let anchor = anchor.unwrap_or(RECT {
        left: cursor.x,
        top: cursor.y,
        right: cursor.x,
        bottom: cursor.y,
    });
    let pivot = POINT {
        x: (anchor.left + anchor.right) / 2,
        y: anchor.top,
    };
    let previous = GetForegroundWindow();
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0),
        class,
        w!("Меню · E Voice"),
        WS_POPUP | WS_CLIPCHILDREN,
        pivot.x,
        pivot.y,
        1,
        1,
        owner,
        None,
        instance,
        None,
    );
    if hwnd.0 == 0 {
        return false;
    }

    let state = crate::gui::dictation_state();
    let dictate = match state {
        DictationState::Ready => w!("Начать запись"),
        DictationState::Recording => w!("Остановить запись"),
        DictationState::Decoding => w!("Распознаю…"),
    };
    let visibility = if crate::float::visible() {
        w!("Скрыть микрофон")
    } else {
        w!("Показать микрофон")
    };
    let shortcut = if hotkey_available {
        crate::settings::load().hotkey_label
    } else {
        "Клавиша недоступна".into()
    };
    let shortcut: Vec<u16> = shortcut.encode_utf16().chain(std::iter::once(0)).collect();

    ui_theme::place_control(
        hwnd,
        ID_TITLE,
        [20, 15, 91, 22],
        w!("E Voice"),
        Control::Label(Font::Section),
        HWND::default(),
    );
    ui_theme::place_control(
        hwnd,
        ID_HINT,
        [106, 17, 146, 20],
        PCWSTR(shortcut.as_ptr()),
        Control::Label(Font::Hint),
        HWND::default(),
    );
    let primary = ui_theme::place_control(
        hwnd,
        ID_DICTATE as i32,
        [12, 46, WIDTH - 24, 35],
        dictate,
        Control::Button,
        HWND::default(),
    );
    if primary.0 == 0 {
        let _ = DestroyWindow(hwnd);
        return false;
    }
    if state == DictationState::Decoding {
        let _ = EnableWindow(primary, false);
    }

    let mut items = vec![
        (ID_SETTINGS, w!("Настройки")),
        (ID_HOTKEY_SETTINGS, w!("Горячая клавиша")),
        (ID_SHOW_TEXT, w!("Последний текст")),
    ];
    if allow_float_toggle {
        items.push((ID_TOGGLE_FLOAT, visibility));
    }
    if crate::float::available() {
        let title = if crate::gui::triple_click_enabled() {
            w!("Отключить вызов к курсору")
        } else {
            w!("Включить вызов к курсору")
        };
        items.push((ID_TRIPLE_CLICK, title));
    }
    items.extend([
        (ID_INSTALL, w!("Установить ярлыки…")),
        (ID_EXIT, w!("Выход")),
    ]);
    let mut row = 91;
    for (id, text) in items {
        if id == ID_INSTALL {
            row += 7;
        }
        let child = ui_theme::place_control(
            hwnd,
            id as i32,
            [12, row, WIDTH - 24, 31],
            text,
            Control::Button,
            HWND::default(),
        );
        if child.0 == 0 {
            let _ = DestroyWindow(hwnd);
            return false;
        }
        row += 32;
    }

    let dpi = Dpi::for_window(hwnd);
    let (width, height) = (dpi.px(WIDTH), dpi.px(row + 9));
    let work = ui_theme::work_area(pivot);
    let gap = dpi.px(8);
    let below = anchor.bottom + gap;
    let y = if below + height <= work.bottom {
        below
    } else {
        anchor.top - gap - height
    };
    let at = ui_theme::fit(
        POINT {
            x: pivot.x - width / 2,
            y,
        },
        width,
        height,
        work,
    );
    ui_theme::style_panel(hwnd, 233);
    ui_theme::reshape(hwnd, width, height);
    let _ = SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        at.x,
        at.y,
        width,
        height,
        SWP_NOACTIVATE,
    );
    OPEN.set(Some(Menu {
        window: hwnd,
        previous,
    }));
    crate::float::activity();
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(if state == DictationState::Decoding {
        GetDlgItem(hwnd, ID_SETTINGS as i32)
    } else {
        primary
    });
    true
}

unsafe fn dismiss(restore: bool) {
    if let Some(menu) = OPEN.take() {
        if restore && IsWindow(menu.previous).as_bool() {
            let _ = SetForegroundWindow(menu.previous);
        }
        let _ = ShowWindow(menu.window, SW_HIDE);
        let _ = DestroyWindow(menu.window);
        crate::float::activity();
    }
}

pub unsafe fn handle_message(msg: &MSG) -> bool {
    let Some(menu) = OPEN.get() else {
        return false;
    };
    if !ui_theme::contains(menu.window, msg.hwnd) {
        return false;
    }
    if msg.message == WM_KEYDOWN {
        let key = msg.wParam.0 as u16;
        if key == VK_ESCAPE.0 {
            dismiss(true);
            return true;
        }
        if key == VK_UP.0 || key == VK_DOWN.0 {
            let next = GetNextDlgTabItem(menu.window, GetFocus(), key == VK_UP.0);
            let _ = SetFocus(next);
            return true;
        }
        if key == VK_RETURN.0 {
            let id = GetDlgCtrlID(GetFocus());
            SendMessageW(menu.window, WM_COMMAND, WPARAM(id as usize), LPARAM(0));
            return true;
        }
    }
    IsDialogMessageW(menu.window, msg).as_bool()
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
            ui_theme::paint_panel(hwnd, &[], None, None);
            LRESULT(0)
        }
        WM_DRAWITEM => {
            let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
            let role = match item.CtlID as usize {
                ID_DICTATE if crate::gui::dictation_state() == DictationState::Recording => {
                    Button::Recording
                }
                ID_DICTATE => Button::Primary,
                ID_EXIT => Button::Exit,
                _ => Button::Menu,
            };
            ui_theme::draw_button(item, role, false);
            LRESULT(1)
        }
        WM_CTLCOLORSTATIC => ui_theme::label_color(
            wparam,
            if HWND(lparam.0) == GetDlgItem(hwnd, ID_HINT) {
                Tone::Accent
            } else {
                Tone::Body
            },
        ),
        WM_ACTIVATE if wparam.0 & 0xffff == WA_INACTIVE as usize => {
            if OPEN.get().is_some_and(|menu| menu.window == hwnd) {
                dismiss(false);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            dismiss(true);
            LRESULT(0)
        }
        WM_COMMAND if (wparam.0 >> 16) as u32 == BN_CLICKED => {
            if OPEN.get().is_some_and(|menu| menu.window == hwnd) {
                let id = wparam.0 & 0xffff;
                dismiss(true);
                crate::gui::run_command(id);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
