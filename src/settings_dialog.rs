use std::cell::RefCell;
use std::sync::OnceLock;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetDlgItem, GetWindowTextLengthW,
    GetWindowTextW, IsDialogMessageW, IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassW,
    SendMessageW, SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow, BM_GETCHECK,
    BM_SETCHECK, BN_CLICKED, CBN_CLOSEUP, CBN_DROPDOWN, CBN_SELCHANGE, CB_ADDSTRING, CB_GETCURSEL,
    CB_GETDROPPEDSTATE, CB_RESETCONTENT, CB_SETCURSEL, CB_SETDROPPEDWIDTH, EN_CHANGE, HTCAPTION,
    IDC_ARROW, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, WINDOW_EX_STYLE,
    WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM,
    WM_ERASEBKGND, WM_KEYDOWN, WM_NCHITTEST, WM_PAINT, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_LAYERED,
    WS_POPUP,
};

use crate::audio::InputDevice;
use crate::gui::{self, DictationState};
use crate::ui_theme::{self, Button, Control, Dpi, Font, Tone};
use crate::{audio, autostart, float, settings};

const ID_HOTKEY_EDIT: i32 = 201;
const ID_SAVE: i32 = 203;
const ID_CLOSE: i32 = 205;
const ID_RESET: i32 = 206;
const ID_RECORD: i32 = 207;
const ID_STATUS: i32 = 208;
const ID_ERROR: i32 = 209;
const ID_PREVIEW: i32 = 211;
const ID_COPY: i32 = 212;
const ID_TRIPLE_CLICK: i32 = 213;
const ID_AUTOSTART: i32 = 214;
const ID_WEBSITE: i32 = 215;
const ID_TELEGRAM: i32 = 216;
const ID_VERSION: i32 = 217;
const ID_AUTO_HIDE: i32 = 218;
const ID_MICROPHONE: i32 = 219;
const ID_AUTO_HIDE_HINT: i32 = 240;

const WIDTH: i32 = 474;
const HEIGHT: i32 = 480;
const FIELDS: [[i32; 4]; 2] = [[164, 177, 182, 32], [20, 336, 434, 46]];
const STATUS_STRIP: [i32; 4] = [20, 62, 434, 48];
const FOOTER_RULE: i32 = 394;
const FOOTER_ROW_Y: i32 = 409;
const FOOTER_ROW_HEIGHT: i32 = 34;
const WM_REFRESH: u32 = WM_APP + 20;

static DIALOG: OnceLock<HWND> = OnceLock::new();

struct MicrophoneList {
    devices: Vec<InputDevice>,
    has_disconnected: bool,
}

thread_local! {
    static MICROPHONES: RefCell<MicrophoneList> = const { RefCell::new(MicrophoneList {
        devices: Vec::new(),
        has_disconnected: false,
    }) };
}

pub fn show() {
    show_dialog(false);
}

pub fn show_hotkey() {
    show_dialog(true);
}

fn show_dialog(focus_hotkey: bool) {
    let hwnd = ensure_dialog();
    if hwnd.0 == 0 {
        return;
    }
    unsafe {
        let was_visible = IsWindowVisible(hwnd).as_bool();
        if !was_visible {
            let settings = settings::load();
            set_text(GetDlgItem(hwnd, ID_ERROR), "");
            set_switch(hwnd, ID_AUTO_HIDE, settings.auto_hide_microphone);
            set_text(GetDlgItem(hwnd, ID_HOTKEY_EDIT), &settings.hotkey_label);
            refresh_microphones(hwnd, &settings.microphone);
        }
        update_autostart(hwnd);
        update_status(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        if focus_hotkey {
            let edit = GetDlgItem(hwnd, ID_HOTKEY_EDIT);
            let _ = SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
        } else if !was_visible {
            let _ = SetFocus(hwnd);
        }
    }
}

pub(crate) fn refresh() {
    if let Some(hwnd) = DIALOG.get() {
        unsafe {
            let _ = PostMessageW(*hwnd, WM_REFRESH, WPARAM(0), LPARAM(0));
        }
    }
}

pub(crate) unsafe fn handle_message(msg: &MSG) -> bool {
    let Some(&hwnd) = DIALOG.get() else {
        return false;
    };
    if !IsWindowVisible(hwnd).as_bool() || !ui_theme::contains(hwnd, msg.hwnd) {
        return false;
    }
    if msg.message == WM_KEYDOWN && msg.wParam.0 as u16 == VK_ESCAPE.0 {
        let combo = GetDlgItem(hwnd, ID_MICROPHONE);
        if SendMessageW(combo, CB_GETDROPPEDSTATE, WPARAM(0), LPARAM(0)).0 != 0 {
            return false;
        }
        let _ = ShowWindow(hwnd, SW_HIDE);
        return true;
    }
    if msg.message == WM_KEYDOWN
        && msg.wParam.0 as u16 == VK_RETURN.0
        && msg.hwnd == GetDlgItem(hwnd, ID_HOTKEY_EDIT)
    {
        on_save(hwnd);
        return true;
    }
    IsDialogMessageW(hwnd, msg).as_bool()
}

fn ensure_dialog() -> HWND {
    if let Some(&hwnd) = DIALOG.get() {
        return hwnd;
    }

    unsafe {
        let Ok(instance) = crate::branding::instance() else {
            return HWND::default();
        };
        let class = w!("EVoiceSettings");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: crate::branding::window_icon(instance),
            lpszClassName: class,
            ..Default::default()
        });

        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_LAYERED.0),
            class,
            w!("E Voice — Настройки"),
            WS_POPUP | WS_CLIPCHILDREN,
            cursor.x,
            cursor.y,
            1,
            1,
            None,
            None,
            instance,
            None,
        );
        if hwnd.0 == 0 {
            return hwnd;
        }
        if !layout_controls(hwnd) {
            let _ = DestroyWindow(hwnd);
            return HWND::default();
        }
        let dpi = Dpi::for_window(hwnd);
        let work = ui_theme::work_area(cursor);
        let at = POINT {
            x: (work.left + work.right - dpi.px(WIDTH)) / 2,
            y: (work.top + work.bottom - dpi.px(HEIGHT)) / 2,
        };
        ui_theme::style_panel(hwnd, 241);
        resize_panel(hwnd, at);
        let _ = DIALOG.set(hwnd);
        hwnd
    }
}

unsafe fn layout_controls(hwnd: HWND) -> bool {
    let label = Control::Label(Font::Body);
    let section = Control::Label(Font::Section);
    let hint = Control::Label(Font::Hint);
    let button = Control::Button;
    let edit = Control::Edit;
    let version = HSTRING::from(format!("Версия {}", env!("CARGO_PKG_VERSION")));
    let controls = [
        (
            231,
            [20, 18, 140, 34],
            w!("Настройки"),
            Control::Label(Font::Title),
        ),
        (ID_TELEGRAM, [165, 20, 75, 29], w!("Telegram"), button),
        (ID_CLOSE, [379, 20, 75, 29], w!("Закрыть"), button),
        (ID_STATUS, [35, 79, 243, 20], w!("Готов к записи"), label),
        (ID_RECORD, [290, 69, 154, 34], w!("Начать запись"), button),
        (232, [20, 126, 434, 21], w!("Диктовка"), section),
        (233, [20, 150, 139, 20], w!("Микрофон"), label),
        (
            ID_MICROPHONE,
            [164, 145, 290, 183],
            PCWSTR::null(),
            Control::ChoiceList,
        ),
        (235, [20, 184, 139, 20], w!("Горячая клавиша"), label),
        (ID_HOTKEY_EDIT, [170, 183, 170, 19], PCWSTR::null(), edit),
        (ID_RESET, [357, 177, 97, 32], w!("Сбросить"), button),
        (239, [20, 221, 140, 22], w!("Тройной щелчок"), label),
        (
            ID_TRIPLE_CLICK,
            [164, 215, 290, 32],
            w!("Включить вызов у курсора"),
            button,
        ),
        (
            ID_AUTOSTART,
            [20, 252, 209, 30],
            w!("Запуск при входе"),
            Control::Switch,
        ),
        (
            ID_AUTO_HIDE,
            [245, 252, 209, 30],
            w!("Скрывать через 10 с"),
            Control::Switch,
        ),
        (
            ID_AUTO_HIDE_HINT,
            [245, 282, 209, 16],
            w!("Тройной щелчок вернёт кнопку."),
            hint,
        ),
        (238, [20, 302, 296, 25], w!("Последний текст"), section),
        (ID_COPY, [334, 299, 120, 30], w!("Скопировать"), button),
        (
            ID_PREVIEW,
            [26, 341, 422, 36],
            PCWSTR::null(),
            Control::Preview,
        ),
        (
            ID_VERSION,
            [20, FOOTER_ROW_Y + (FOOTER_ROW_HEIGHT - 18) / 2, 128, 18],
            PCWSTR(version.as_ptr()),
            hint,
        ),
        (
            ID_WEBSITE,
            [166, FOOTER_ROW_Y, 142, FOOTER_ROW_HEIGHT],
            w!("Эвектум онлайн"),
            button,
        ),
        (
            ID_SAVE,
            [330, FOOTER_ROW_Y, 124, FOOTER_ROW_HEIGHT],
            w!("Сохранить"),
            button,
        ),
        (ID_ERROR, [20, 446, 434, 32], PCWSTR::null(), hint),
    ];
    controls.into_iter().all(|(id, rect, text, kind)| {
        ui_theme::place_control(hwnd, id, rect, text, kind, GetDlgItem(hwnd, id)).0 != 0
    })
}

unsafe fn resize_panel(hwnd: HWND, at: POINT) {
    let dpi = Dpi::for_window(hwnd);
    let (width, height) = (dpi.px(WIDTH), dpi.px(HEIGHT));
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
            ui_theme::paint_panel(hwnd, &FIELDS, Some(STATUS_STRIP), Some(FOOTER_RULE));
            LRESULT(0)
        }
        WM_DRAWITEM => {
            let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
            if item.CtlID as i32 == ID_MICROPHONE {
                ui_theme::draw_choice(item);
                return LRESULT(1);
            }
            let role = match item.CtlID as i32 {
                ID_RECORD if gui::dictation_state() == DictationState::Recording => {
                    Button::Recording
                }
                ID_RECORD | ID_SAVE => Button::Primary,
                ID_WEBSITE => Button::Website,
                ID_CLOSE | ID_TELEGRAM => Button::Quiet,
                _ => Button::Secondary,
            };
            ui_theme::draw_button(item, role, item.CtlID as i32 == ID_RECORD);
            LRESULT(1)
        }
        WM_CTLCOLORSTATIC => {
            let child = HWND(lparam.0);
            if child == GetDlgItem(hwnd, ID_PREVIEW) {
                ui_theme::edit_color(wparam)
            } else {
                let tone = if child == GetDlgItem(hwnd, ID_STATUS) {
                    Tone::Status
                } else if child == GetDlgItem(hwnd, ID_ERROR) {
                    Tone::Error
                } else if child == GetDlgItem(hwnd, ID_AUTO_HIDE_HINT) {
                    Tone::Muted
                } else {
                    Tone::Body
                };
                ui_theme::label_color(wparam, tone)
            }
        }
        WM_CTLCOLOREDIT => ui_theme::edit_color(wparam),
        WM_DPICHANGED => {
            if DIALOG.get() == Some(&hwnd) {
                let suggested = *(lparam.0 as *const RECT);
                let _ = layout_controls(hwnd);
                resize_panel(
                    hwnd,
                    POINT {
                        x: suggested.left,
                        y: suggested.top,
                    },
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
            let dpi = Dpi::for_window(hwnd);
            if point.y >= 0 && point.y < dpi.px(54) && point.x >= 0 && point.x < dpi.px(351) {
                LRESULT(HTCAPTION as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_REFRESH => {
            if IsWindowVisible(hwnd).as_bool() {
                update_status(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND
            if ((wparam.0 >> 16) & 0xffff) as u32 == EN_CHANGE
                && (wparam.0 & 0xffff) as i32 == ID_HOTKEY_EDIT =>
        {
            set_text(GetDlgItem(hwnd, ID_ERROR), "");
            LRESULT(0)
        }
        WM_COMMAND
            if (wparam.0 & 0xffff) as i32 == ID_MICROPHONE
                && (wparam.0 >> 16) as u32 == CBN_DROPDOWN =>
        {
            let selected = selected_microphone(hwnd).unwrap_or_default();
            refresh_microphones(hwnd, &selected);
            LRESULT(0)
        }
        WM_COMMAND
            if (wparam.0 & 0xffff) as i32 == ID_MICROPHONE
                && matches!((wparam.0 >> 16) as u32, CBN_SELCHANGE | CBN_CLOSEUP) =>
        {
            let _ = InvalidateRect(GetDlgItem(hwnd, ID_MICROPHONE), None, false);
            LRESULT(0)
        }
        WM_COMMAND if ((wparam.0 >> 16) & 0xffff) as u32 == BN_CLICKED => {
            match (wparam.0 & 0xffff) as i32 {
                ID_SAVE => on_save(hwnd),
                ID_CLOSE => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                ID_RESET => set_text(GetDlgItem(hwnd, ID_HOTKEY_EDIT), settings::DEFAULT_HOTKEY),
                ID_RECORD => gui::toggle_dictation(),
                ID_TRIPLE_CLICK => {
                    if let Err(error) = gui::toggle_triple_click() {
                        show_error(hwnd, None, &error);
                    }
                }
                ID_AUTOSTART => {
                    let result = autostart::Registration::current_user()
                        .and_then(|entry| entry.set_enabled(switch_checked(hwnd, ID_AUTOSTART)));
                    update_autostart(hwnd);
                    match result {
                        Ok(()) => set_text(GetDlgItem(hwnd, ID_ERROR), ""),
                        Err(error) => show_error(hwnd, None, &format!("Автозапуск. {error}")),
                    }
                }
                ID_AUTO_HIDE => {
                    let mut saved = settings::load();
                    let previous = saved.auto_hide_microphone;
                    saved.auto_hide_microphone = switch_checked(hwnd, ID_AUTO_HIDE);
                    match settings::save(&saved) {
                        Ok(()) => {
                            float::set_auto_hide(saved.auto_hide_microphone);
                            set_text(GetDlgItem(hwnd, ID_ERROR), "");
                        }
                        Err(error) => {
                            set_switch(hwnd, ID_AUTO_HIDE, previous);
                            show_error(
                                hwnd,
                                None,
                                &format!("Не удалось сохранить настройку. {error}"),
                            );
                        }
                    }
                }
                ID_WEBSITE => open_link(hwnd, w!("https://evectum.online/")),
                ID_TELEGRAM => open_link(hwnd, w!("https://t.me/evectum_updates")),
                ID_COPY => {
                    let text = gui::last_text();
                    if !text.is_empty() {
                        if let Err(error) = crate::clipboard::copy(hwnd, &text) {
                            show_error(hwnd, None, &error);
                        }
                    }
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

unsafe fn open_link(hwnd: HWND, url: PCWSTR) {
    let opened = ShellExecuteW(hwnd, w!("open"), url, None, None, SW_SHOWNORMAL);
    if opened.0 <= 32 {
        show_error(hwnd, None, "Не удалось открыть ссылку в браузере.");
    }
}

unsafe fn switch_checked(hwnd: HWND, id: i32) -> bool {
    SendMessageW(GetDlgItem(hwnd, id), BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1
}

unsafe fn set_switch(hwnd: HWND, id: i32, enabled: bool) {
    SendMessageW(
        GetDlgItem(hwnd, id),
        BM_SETCHECK,
        WPARAM(usize::from(enabled)),
        LPARAM(0),
    );
}

unsafe fn update_autostart(hwnd: HWND) {
    let state = autostart::Registration::current_user().and_then(|entry| entry.active());
    set_switch(hwnd, ID_AUTOSTART, matches!(state, Ok(true)));
}

unsafe fn selected_microphone(hwnd: HWND) -> Option<InputDevice> {
    let combo = GetDlgItem(hwnd, ID_MICROPHONE);
    let row = SendMessageW(combo, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
    MICROPHONES.with(|list| list.borrow().devices.get(row as usize).cloned())
}

unsafe fn refresh_microphones(hwnd: HWND, selected: &InputDevice) {
    let mut available = match audio::input_devices() {
        Ok(devices) => devices,
        Err(error) => {
            show_error(
                hwnd,
                None,
                &format!("Не удалось получить список микрофонов. {error}"),
            );
            Vec::new()
        }
    };
    let missing =
        !selected.id.is_empty() && available.iter().all(|device| device.id != selected.id);
    if missing {
        available.push(selected.clone());
    }
    available.insert(0, InputDevice::default());
    let row = available
        .iter()
        .position(|device| device.id == selected.id)
        .unwrap_or(0);
    let combo = GetDlgItem(hwnd, ID_MICROPHONE);
    let changed = MICROPHONES.with(|list| {
        let list = list.borrow();
        list.devices != available || list.has_disconnected != missing
    });
    if changed {
        SendMessageW(combo, CB_RESETCONTENT, WPARAM(0), LPARAM(0));
        for (index, device) in available.iter().enumerate() {
            let label = if index == 0 {
                "Системный микрофон".into()
            } else if missing && index == row {
                let name = if device.name.is_empty() {
                    "Выбранный микрофон"
                } else {
                    &device.name
                };
                format!("{name} · недоступен")
            } else if available[1..]
                .iter()
                .filter(|other| other.name == device.name)
                .count()
                > 1
            {
                let number = available[1..=index]
                    .iter()
                    .filter(|other| other.name == device.name)
                    .count();
                format!("{} ({number})", device.name)
            } else {
                device.name.clone()
            };
            let label = HSTRING::from(label);
            SendMessageW(
                combo,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(label.as_ptr() as isize),
            );
        }
        MICROPHONES.with(|list| {
            *list.borrow_mut() = MicrophoneList {
                devices: available,
                has_disconnected: missing,
            };
        });
    }
    let width = Dpi::for_window(hwnd).px(385);
    SendMessageW(combo, CB_SETDROPPEDWIDTH, WPARAM(width as usize), LPARAM(0));
    SendMessageW(combo, CB_SETCURSEL, WPARAM(row), LPARAM(0));
}

unsafe fn update_status(hwnd: HWND) {
    let state = gui::dictation_state();
    let (status, button) = match state {
        DictationState::Ready => ("Готов к записи", "Начать запись"),
        DictationState::Recording => ("Идёт запись", "Остановить запись"),
        DictationState::Decoding => ("Распознаю…", "Распознаю…"),
    };
    let record = GetDlgItem(hwnd, ID_RECORD);
    set_text(GetDlgItem(hwnd, ID_STATUS), status);
    set_text(record, button);
    let _ = EnableWindow(record, state != DictationState::Decoding);
    let _ = InvalidateRect(record, None, false);

    set_text(
        GetDlgItem(hwnd, ID_TRIPLE_CLICK),
        if gui::triple_click_enabled() {
            "Отключить вызов у курсора"
        } else {
            "Включить вызов у курсора"
        },
    );
    let text = gui::last_text();
    let _ = EnableWindow(GetDlgItem(hwnd, ID_COPY), !text.is_empty());
    let preview = GetDlgItem(hwnd, ID_PREVIEW);
    let display = if text.is_empty() {
        "Пока нет распознанного текста."
    } else {
        &text
    };
    if read_edit(preview) != display {
        set_text(preview, display);
    }
}

unsafe fn on_save(hwnd: HWND) {
    let hotkey = read_edit(GetDlgItem(hwnd, ID_HOTKEY_EDIT));

    let (mods, vk, label) = match settings::parse_hotkey(&hotkey) {
        Ok(x) => x,
        Err(e) => {
            show_error(hwnd, Some(ID_HOTKEY_EDIT), &e);
            return;
        }
    };

    // Прежние значения — для отката, если запись настроек не удастся.
    let old = settings::load();

    // Сначала применяем хоткей; при неудаче (занят) ничего не сохраняем.
    if !crate::gui::apply_hotkey(mods, vk) {
        show_error(
            hwnd,
            Some(ID_HOTKEY_EDIT),
            "Сочетание занято. Выберите другую клавишу.",
        );
        return;
    }

    let s = settings::Settings {
        hotkey_modifiers: mods,
        hotkey_vk: vk,
        hotkey_label: label,
        microphone: selected_microphone(hwnd).unwrap_or_else(|| old.microphone.clone()),
        ..old
    };

    if settings::save(&s).is_err() {
        // Откат: возвращаем прежнюю горячую клавишу.
        crate::gui::apply_hotkey(old.hotkey_modifiers, old.hotkey_vk);
        show_error(
            hwnd,
            None,
            "Не удалось сохранить настройки. Проверьте доступ к папке E Voice.",
        );
        return;
    }

    let _ = ShowWindow(hwnd, SW_HIDE);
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

unsafe fn show_error(hwnd: HWND, field: Option<i32>, text: &str) {
    set_text(GetDlgItem(hwnd, ID_ERROR), text);
    if let Some(field) = field {
        let edit = GetDlgItem(hwnd, field);
        let _ = SetFocus(edit);
        SendMessageW(edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
    }
}
