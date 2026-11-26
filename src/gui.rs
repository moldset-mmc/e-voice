use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use sherpa_onnx::OfflineRecognizer;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    NOTIFY_ICON_DATA_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, KillTimer, LoadCursorW, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetTimer,
    TrackPopupMenuEx, TranslateMessage, IDC_ARROW, MB_ICONERROR, MB_OK, MESSAGEBOX_STYLE,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP,
    WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

use crate::{audio, config, dictation, engine, float, settings, text_insert};
pub(crate) use dictation::State as DictationState;

const HOTKEY_ID: i32 = 1;
const TRAY_ID: u32 = 1;
const TRAY_RETRY_TIMER: usize = 1;
const WM_TRAY: u32 = WM_APP + 1;
const WM_SHOW_POPUP: u32 = WM_APP + 2;
const WM_SHOW_ERROR: u32 = WM_APP + 3;
const WM_TRAY_RESULT: u32 = WM_APP + 4;
const ID_DICTATE: usize = 1001;
const ID_SETTINGS: usize = 1002;
const ID_INSTALL: usize = 1003;
const ID_EXIT: usize = 1004;
const ID_SHOW_TEXT: usize = 1005;

//: Максимальная длительность одной диктовки (как в speech_engine.py) — 10 минут.
const MAX_DICTATION: Duration = Duration::from_secs(600);

static RECOGNIZER: OnceLock<Arc<OfflineRecognizer>> = OnceLock::new();
static SESSION: dictation::Session = dictation::Session::new();
static STOP: AtomicBool = AtomicBool::new(false);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static DICTATION_WORKERS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);
static TRAY_HWND: OnceLock<HWND> = OnceLock::new();
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
static ADDING_TRAY: AtomicBool = AtomicBool::new(false);
static LAST_TEXT: Mutex<Option<String>> = Mutex::new(None);
static MODEL_DIR: OnceLock<PathBuf> = OnceLock::new();
static CURRENT_HOTKEY: Mutex<Option<(u32, u16)>> = Mutex::new(None);

/// Запускает резидентный GUI: иконка в трее + глобальная горячая клавиша + диктовка.
pub fn run(cli_model_dir: Option<&Path>) -> Result<(), String> {
    let s = settings::load();
    let model_dir: PathBuf = cli_model_dir
        .map(|p| p.to_path_buf())
        .or_else(|| s.model_dir.clone())
        .unwrap_or_else(settings::default_model_dir);
    let _ = MODEL_DIR.set(model_dir.clone());

    // Модель грузим один раз и делим между потоками (OfflineRecognizer — Send + Sync).
    let recognizer = match config::build_recognizer(&model_dir) {
        Ok(r) => Arc::new(r),
        Err(e) => {
            return Err(format!(
                "{e}\n\nИсправьте каталог модели в настройках (файл {}) или удалите этот файл для сброса настроек.",
                settings::config_path().display()
            ));
        }
    };
    let _ = RECOGNIZER.set(recognizer);

    unsafe {
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        if taskbar_created != 0 {
            let _ = TASKBAR_CREATED.set(taskbar_created);
        }
        let class = w!("EVoiceTray");
        let hinstance = HINSTANCE(GetModuleHandleW(None).map_err(|e| e.to_string())?.0);

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: crate::branding::window_icon(hinstance),
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err("RegisterClassW failed".to_string());
        }

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("EVoice"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        );
        if hwnd.0 == 0 {
            return Err("CreateWindowExW failed".to_string());
        }
        let _ = TRAY_HWND.set(hwnd);

        if float::create(hinstance).0 != 0 {
            request_tray_icon(hwnd);
        } else if !add_tray_icon(hwnd) {
            let _ = DestroyWindow(hwnd);
            return Err("Не удалось открыть элементы управления EVoice.".to_string());
        }

        // Глобальная горячая клавиша из настроек (по умолчанию Ctrl+Alt+Space).
        // При конфликте остаётся управление кнопкой, а сочетание можно сменить в её меню.
        let hotkey_ok = RegisterHotKey(
            hwnd,
            HOTKEY_ID,
            HOT_KEY_MODIFIERS(s.hotkey_modifiers),
            s.hotkey_vk as u32,
        )
        .is_ok();
        *CURRENT_HOTKEY.lock().expect("hotkey") = if hotkey_ok {
            Some((s.hotkey_modifiers, s.hotkey_vk))
        } else {
            None
        };

        let mut msg = MSG::default();
        loop {
            let res = GetMessageW(&mut msg, None, 0, 0);
            if res.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }

        cleanup(hwnd);
        Ok(())
    }
}

pub(crate) fn dictation_state() -> DictationState {
    SESSION.state()
}

pub(crate) fn show_controls_menu() {
    if let Some(hwnd) = TRAY_HWND.get() {
        unsafe { show_controls(*hwnd) };
    }
}

/// Переключает диктовку: первое нажатие — старт, второе — остановка.
pub(crate) fn toggle_dictation() {
    if SHUTTING_DOWN.load(Ordering::Acquire) {
        return;
    }
    match SESSION.state() {
        DictationState::Ready => start_dictation(),
        DictationState::Recording => STOP.store(true, Ordering::Release),
        DictationState::Decoding => {}
    }
}

fn start_dictation() {
    let Some(recognizer) = RECOGNIZER.get().cloned() else {
        return;
    };
    // Не угадываем цель по предыдущему окну: если редактор нельзя идентифицировать,
    // диктовка всё равно доступна, а результат останется в окне EVoice.
    let target = text_insert::capture_target();
    if !SESSION.start() {
        return;
    }
    STOP.store(false, Ordering::Release);
    float::refresh();
    let worker = std::thread::spawn(move || {
        let result = record_and_decode(recognizer);
        if !SHUTTING_DOWN.load(Ordering::Acquire) {
            let outcome = dictation::deliver(result, |s| {
                target.and_then(|t| text_insert::insert_text_into(&t, s))
            });
            match outcome {
                dictation::Outcome::Delivered(text) => {
                    *LAST_TEXT.lock().expect("last text") = Some(text)
                }
                dictation::Outcome::ForCopy(text) => {
                    *LAST_TEXT.lock().expect("last text") = Some(text);
                    if let Some(hwnd) = TRAY_HWND.get() {
                        let _ = unsafe { PostMessageW(*hwnd, WM_SHOW_POPUP, WPARAM(0), LPARAM(0)) };
                    }
                }
                dictation::Outcome::Notice(msg) => report_dictation_error(msg),
            }
        }
        SESSION.finish();
        float::refresh();
    });
    let mut workers = DICTATION_WORKERS.lock().expect("dictation workers");
    workers.retain(|worker| !worker.is_finished());
    workers.push(worker);
}

fn report_dictation_error(message: String) {
    *LAST_ERROR.lock().expect("last error") = Some(message);
    if let Some(hwnd) = TRAY_HWND.get() {
        let _ = unsafe { PostMessageW(*hwnd, WM_SHOW_ERROR, WPARAM(0), LPARAM(0)) };
    }
}

/// Не возвращаем кнопку в готовность до конца доставки предыдущей фразы.
fn record_and_decode(recognizer: Arc<OfflineRecognizer>) -> Result<String, String> {
    let mut recorder = audio::Recorder::start()?;
    let rate = recorder.rate;
    let deadline = Instant::now() + MAX_DICTATION;
    while !STOP.load(Ordering::Acquire) && !recorder.is_failed() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let samples = recorder.stop();
    SESSION.processing();
    float::refresh();
    if let Some(e) = recorder.take_error() {
        return Err(format!("Ошибка микрофона: {e}"));
    }
    if SHUTTING_DOWN.load(Ordering::Acquire) || samples.len() < (rate / 5) as usize {
        return Ok(String::new());
    }
    Ok(engine::transcribe(&recognizer, &samples, rate as i32))
}

/// Показывает окно ошибки (для запуска без консоли).
pub(crate) fn show_error_box(msg: &str) {
    unsafe {
        let wide: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = MessageBoxW(
            None,
            PCWSTR(wide.as_ptr()),
            w!("EVoice"),
            MESSAGEBOX_STYLE(MB_OK.0 | MB_ICONERROR.0),
        );
    }
}

/// Устанавливает ярлыки (меню «Пуск» и рабочий стол) из работающего GUI.
fn do_install() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let model_dir = MODEL_DIR
        .get()
        .cloned()
        .unwrap_or_else(settings::default_model_dir);
    if let Err(e) = crate::install::install(&exe, &model_dir) {
        show_error_box(&e);
    }
}

/// Перерегистрирует глобальную горячую клавишу. При неудаче (клавиша занята)
/// возвращает false и восстанавливает прежнюю регистрацию.
pub(crate) fn apply_hotkey(mods: u32, vk: u16) -> bool {
    let Some(hwnd) = TRAY_HWND.get() else {
        return false;
    };
    let hwnd = *hwnd;
    let mut current = CURRENT_HOTKEY.lock().expect("hotkey");
    if *current == Some((mods, vk)) {
        return true; // сочетание не изменилось
    }
    let old = *current;
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        match RegisterHotKey(hwnd, HOTKEY_ID, HOT_KEY_MODIFIERS(mods), vk as u32) {
            Ok(()) => {
                *current = Some((mods, vk));
                true
            }
            Err(_) => {
                // Откат: возвращаем прежнюю клавишу.
                if let Some((old_mods, old_vk)) = old {
                    let _ =
                        RegisterHotKey(hwnd, HOTKEY_ID, HOT_KEY_MODIFIERS(old_mods), old_vk as u32);
                    *current = Some((old_mods, old_vk));
                } else {
                    *current = None;
                }
                false
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == TRAY_RETRY_TIMER => {
            let _ = KillTimer(hwnd, TRAY_RETRY_TIMER);
            request_tray_icon(hwnd);
            LRESULT(0)
        }
        WM_TRAY_RESULT => {
            ADDING_TRAY.store(false, Ordering::SeqCst);
            if wparam.0 == 0 {
                let _ = SetTimer(hwnd, TRAY_RETRY_TIMER, 1500, None);
            }
            LRESULT(0)
        }
        _ if TASKBAR_CREATED.get() == Some(&msg) => {
            request_tray_icon(hwnd);
            LRESULT(0)
        }
        WM_TRAY => {
            match lparam.0 as u32 {
                WM_RBUTTONUP => unsafe { show_controls(hwnd) },
                WM_LBUTTONUP => toggle_dictation(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                toggle_dictation();
            }
            LRESULT(0)
        }
        WM_SHOW_POPUP => {
            let text = LAST_TEXT
                .lock()
                .expect("last text")
                .clone()
                .unwrap_or_default();
            crate::popup::show_for_copy(&text);
            LRESULT(0)
        }
        WM_SHOW_ERROR => {
            let msg = LAST_ERROR
                .lock()
                .expect("last error")
                .clone()
                .unwrap_or_default();
            if !msg.is_empty() {
                crate::popup::show_notice(&msg);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                ID_DICTATE => toggle_dictation(),
                ID_SETTINGS => crate::settings_dialog::show(),
                ID_INSTALL => do_install(),
                ID_SHOW_TEXT => {
                    let text = LAST_TEXT
                        .lock()
                        .expect("last text")
                        .clone()
                        .unwrap_or_default();
                    if text.is_empty() {
                        crate::popup::show_notice("Пока нет распознанного текста.");
                    } else {
                        crate::popup::show(&text);
                    }
                }
                ID_EXIT => {
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            SHUTTING_DOWN.store(true, Ordering::SeqCst);
            STOP.store(true, Ordering::SeqCst);
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn show_controls(hwnd: HWND) {
    let menu = match CreatePopupMenu() {
        Ok(m) => m,
        Err(_) => return,
    };
    if CURRENT_HOTKEY.lock().expect("hotkey").is_none() {
        let _ = AppendMenuW(
            menu,
            MF_STRING | MF_GRAYED,
            0,
            w!("Горячая клавиша недоступна"),
        );
    }
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        ID_DICTATE,
        w!("Начать/остановить диктовку"),
    );
    let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS, w!("Настройки…"));
    let _ = AppendMenuW(menu, MF_STRING, ID_INSTALL, w!("Установить ярлыки…"));
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        ID_SHOW_TEXT,
        w!("Показать последний результат"),
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, ID_EXIT, w!("Выход"));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);

    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenuEx(
        menu,
        TPM_RIGHTBUTTON.0 | TPM_BOTTOMALIGN.0 | TPM_LEFTALIGN.0,
        pt.x,
        pt.y,
        hwnd,
        None,
    );
    let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
}

fn request_tray_icon(hwnd: HWND) {
    if ADDING_TRAY.swap(true, Ordering::SeqCst) {
        return;
    }
    // Ожидание ответа Explorer не должно задерживать щелчки по кнопке.
    std::thread::spawn(move || unsafe {
        let added = add_tray_icon(hwnd);
        let _ = PostMessageW(hwnd, WM_TRAY_RESULT, WPARAM(usize::from(added)), LPARAM(0));
    });
}

unsafe fn add_tray_icon(hwnd: HWND) -> bool {
    let Ok(icon) = crate::branding::tray_icon() else {
        return false;
    };
    let mut tip = [0u16; 128];
    let src: Vec<u16> = "EVoice".encode_utf16().collect();
    let n = src.len().min(tip.len());
    tip[..n].copy_from_slice(&src[..n]);

    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        uFlags: NOTIFY_ICON_DATA_FLAGS(NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0),
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        szTip: tip,
        ..Default::default()
    };
    Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
}

unsafe fn cleanup(hwnd: HWND) {
    SHUTTING_DOWN.store(true, Ordering::SeqCst);
    STOP.store(true, Ordering::SeqCst);
    // Не завершаем процесс, пока нативное распознавание ещё использует модель.
    let workers = std::mem::take(&mut *DICTATION_WORKERS.lock().expect("dictation workers"));
    for worker in workers {
        let _ = worker.join();
    }
    let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}
