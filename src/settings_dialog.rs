use std::path::PathBuf;
use std::sync::Mutex;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetDlgItem, GetWindowTextLengthW, GetWindowTextW, LoadCursorW,
    LoadIconW, MessageBoxW, RegisterClassW, SetForegroundWindow, SetWindowTextW, ShowWindow,
    BN_CLICKED, BS_PUSHBUTTON, ES_AUTOHSCROLL, HMENU, IDC_ARROW, IDI_APPLICATION, MB_ICONERROR,
    MB_OK, MESSAGEBOX_STYLE, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND,
    WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::settings;

const ID_HOTKEY_EDIT: i32 = 201;
const ID_MODEL_EDIT: i32 = 202;
const ID_SAVE: i32 = 203;
const ID_CANCEL: i32 = 204;

static DLG_HWND: Mutex<Option<HWND>> = Mutex::new(None);

/// Показывает диалог настроек (создаёт при первом вызове) и заполняет поля.
pub fn show() {
    let hwnd = ensure_dialog();
    if hwnd.0 == 0 {
        return;
    }
    unsafe {
        let s = settings::load();
        set_edit_text(GetDlgItem(hwnd, ID_HOTKEY_EDIT), &s.hotkey_label);
        let model = s
            .model_dir
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        set_edit_text(GetDlgItem(hwnd, ID_MODEL_EDIT), &model);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

fn ensure_dialog() -> HWND {
    if let Some(hwnd) = *DLG_HWND.lock().expect("dlg hwnd") {
        return hwnd;
    }
    unsafe {
        let hinstance = HINSTANCE(GetModuleHandleW(None).expect("hmodule").0);
        let class = w!("EVoiceSettings");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dialog_wnd_proc),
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
            w!("EVoice — Настройки"),
            WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0),
            200,
            200,
            400,
            200,
            None,
            None,
            hinstance,
            None,
        );
        if hwnd.0 == 0 {
            return hwnd;
        }

        create_child(
            hinstance,
            hwnd,
            w!("STATIC"),
            w!("Горячая клавиша:"),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0),
            12,
            12,
            200,
            18,
            0,
        );
        create_child(
            hinstance,
            hwnd,
            w!("EDIT"),
            PCWSTR::null(),
            edit_style(),
            12,
            34,
            360,
            24,
            ID_HOTKEY_EDIT,
        );
        create_child(
            hinstance,
            hwnd,
            w!("STATIC"),
            w!("Каталог модели (пусто — рядом с программой):"),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0),
            12,
            66,
            360,
            18,
            0,
        );
        create_child(
            hinstance,
            hwnd,
            w!("EDIT"),
            PCWSTR::null(),
            edit_style(),
            12,
            88,
            360,
            24,
            ID_MODEL_EDIT,
        );
        create_child(
            hinstance,
            hwnd,
            w!("BUTTON"),
            w!("Сохранить"),
            button_style(),
            180,
            130,
            90,
            28,
            ID_SAVE,
        );
        create_child(
            hinstance,
            hwnd,
            w!("BUTTON"),
            w!("Отмена"),
            button_style(),
            280,
            130,
            90,
            28,
            ID_CANCEL,
        );

        *DLG_HWND.lock().expect("dlg hwnd") = Some(hwnd);
        hwnd
    }
}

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
    WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32)
}

fn button_style() -> WINDOW_STYLE {
    WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_PUSHBUTTON as u32)
}

unsafe extern "system" fn dialog_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let id = (wparam.0 & 0xFFFF) as i32;
            if code == BN_CLICKED {
                match id {
                    ID_SAVE => on_save(hwnd),
                    ID_CANCEL => {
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

unsafe fn on_save(hwnd: HWND) {
    let hotkey = read_edit(GetDlgItem(hwnd, ID_HOTKEY_EDIT));
    let model = read_edit(GetDlgItem(hwnd, ID_MODEL_EDIT));

    let (mods, vk, label) = match settings::parse_hotkey(&hotkey) {
        Ok(x) => x,
        Err(e) => {
            show_error(hwnd, &e);
            return;
        }
    };

    // Проверяем ПОЛНЫЙ комплект модели до сохранения, чтобы не заблокировать запуск.
    let model_dir = if model.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(model.trim()))
    };
    if let Some(dir) = &model_dir {
        if let Err(e) = crate::config::check_model_files(dir) {
            show_error(hwnd, &format!("{e}\n\nКаталог: {}", dir.display()));
            return;
        }
    }

    // Прежние значения — для отката, если запись настроек не удастся.
    let old = settings::load();

    // Сначала применяем хоткей; при неудаче (занят) ничего не сохраняем.
    if !crate::gui::apply_hotkey(mods, vk) {
        show_error(
            hwnd,
            "Эта горячая клавиша уже занята другой программой. Выберите другую.",
        );
        return;
    }

    let s = settings::Settings {
        hotkey_modifiers: mods,
        hotkey_vk: vk,
        hotkey_label: label,
        model_dir,
    };

    if let Err(e) = settings::save(&s) {
        // Откат: возвращаем прежнюю горячую клавишу.
        crate::gui::apply_hotkey(old.hotkey_modifiers, old.hotkey_vk);
        show_error(hwnd, &format!("Не удалось сохранить настройки: {e}"));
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

unsafe fn set_edit_text(hwnd: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
}

unsafe fn show_error(hwnd: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = MessageBoxW(
        hwnd,
        PCWSTR(wide.as_ptr()),
        w!("EVoice"),
        MESSAGEBOX_STYLE(MB_OK.0 | MB_ICONERROR.0),
    );
}
