use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use sherpa_onnx::OfflineRecognizer;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    POINT, RECT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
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

use crate::{
    audio, autostart, clipboard, config, control_menu, dictation, engine, float, mouse_gesture,
    settings, settings_dialog, text_insert,
};
pub(crate) use dictation::State as DictationState;

const HOTKEY_ID: i32 = 1;
const TRAY_ID: u32 = 1;
const TRAY_RETRY_TIMER: usize = 1;
const WM_TRAY: u32 = WM_APP + 1;
const WM_SHOW_POPUP: u32 = WM_APP + 2;
const WM_SHOW_ERROR: u32 = WM_APP + 3;
const WM_TRAY_RESULT: u32 = WM_APP + 4;
const WM_SUMMON_FLOAT: u32 = WM_APP + 5;
pub(crate) const ID_DICTATE: usize = 1001;
pub(crate) const ID_SETTINGS: usize = 1002;
pub(crate) const ID_INSTALL: usize = 1003;
pub(crate) const ID_EXIT: usize = 1004;
pub(crate) const ID_SHOW_TEXT: usize = 1005;
pub(crate) const ID_HOTKEY_SETTINGS: usize = 1006;
pub(crate) const ID_TOGGLE_FLOAT: usize = 1007;
pub(crate) const ID_TRIPLE_CLICK: usize = 1008;

//: Максимальная длительность одной диктовки (как в speech_engine.py) — 10 минут.
const MAX_DICTATION: Duration = Duration::from_secs(600);

static RECOGNIZER: OnceLock<Arc<OfflineRecognizer>> = OnceLock::new();
static SESSION: dictation::Session = dictation::Session::new();
static STOP: AtomicBool = AtomicBool::new(false);
static STOP_TARGET: Mutex<Option<text_insert::PendingTarget>> = Mutex::new(None);
static SUMMON_WHEN_VISIBLE: AtomicBool = AtomicBool::new(false);
static CLICK_GESTURE: Mutex<Option<mouse_gesture::Gesture>> = Mutex::new(None);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static DICTATION_WORKERS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);
static TRAY_HWND: OnceLock<HWND> = OnceLock::new();
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
static ADDING_TRAY: AtomicBool = AtomicBool::new(false);
static TRAY_READY: AtomicBool = AtomicBool::new(false);
static LAST_TEXT: Mutex<Option<String>> = Mutex::new(None);
static MODEL_DIR: OnceLock<PathBuf> = OnceLock::new();
static CURRENT_HOTKEY: Mutex<Option<(u32, u16)>> = Mutex::new(None);

/// Запускает резидентный GUI: иконка в трее + глобальная горячая клавиша + диктовка.
pub fn run(cli_model_dir: Option<&Path>, at_logon: bool) -> Result<(), String> {
    let start = autostart::Registration::current_user();
    if at_logon && !matches!(start.as_ref().map(|entry| entry.enabled()), Ok(Ok(true))) {
        return Ok(());
    }
    let Some(_instance) = GuiInstance::acquire()? else {
        return Ok(());
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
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
                "{e}\n\nПроверьте файлы модели в папке {}. Чтобы вернуть модель из архива, очистите значение model_dir в файле {}.",
                model_dir.display(),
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
        } else {
            TRAY_READY.store(true, Ordering::Release);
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

        if float::available() {
            float::set_auto_hide(s.auto_hide_microphone);
            if let Err(error) = enable_triple_click(hwnd) {
                report_dictation_error(format!(
                    "Не удалось включить вызов тройным щелчком. {error}"
                ));
            } else {
                SUMMON_WHEN_VISIBLE.store(s.triple_click, Ordering::Release);
            }
        }
        if !at_logon {
            let registration = start.and_then(|startup| {
                let exe = std::env::current_exe().map_err(|error| error.to_string())?;
                startup.sync(&exe, false)
            });
            if let Err(error) = registration {
                eprintln!("Не удалось настроить автозапуск E Voice. {error}");
            }
        }
        let mut msg = MSG::default();
        loop {
            let res = GetMessageW(&mut msg, None, 0, 0);
            if res.0 <= 0 {
                break;
            }
            if !control_menu::handle_message(&msg)
                && !settings_dialog::handle_message(&msg)
                && !crate::popup::handle_message(&msg)
            {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }

        cleanup(hwnd);
        Ok(())
    }
}

struct GuiInstance(HANDLE);

impl GuiInstance {
    fn acquire() -> Result<Option<Self>, String> {
        unsafe {
            let handle = CreateMutexW(None, false, w!("Local\\EVoice.Rust.GUI"))
                .map_err(|error| error.to_string())?;
            let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
            Ok((!already_running).then_some(Self(handle)))
        }
    }
}

impl Drop for GuiInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(crate) fn dictation_state() -> DictationState {
    SESSION.state()
}

pub(crate) fn show_controls_menu(anchor: Option<RECT>) {
    if let Some(&hwnd) = TRAY_HWND.get() {
        let hotkey_available = CURRENT_HOTKEY.lock().expect("hotkey").is_some();
        let allow_float_toggle = float::available() && TRAY_READY.load(Ordering::Acquire);
        unsafe {
            if !control_menu::show(hwnd, anchor, allow_float_toggle, hotkey_available) {
                show_system_menu(hwnd);
            }
        }
    }
}

pub(crate) fn last_text() -> String {
    LAST_TEXT
        .lock()
        .expect("last text")
        .clone()
        .unwrap_or_default()
}

pub(crate) fn triple_click_enabled() -> bool {
    SUMMON_WHEN_VISIBLE.load(Ordering::Acquire)
}

fn enable_triple_click(hwnd: HWND) -> Result<(), String> {
    let mut gesture = CLICK_GESTURE.lock().expect("gesture");
    if gesture.is_none() {
        *gesture = Some(mouse_gesture::Gesture::start(hwnd, WM_SUMMON_FLOAT)?);
    }
    Ok(())
}

pub(crate) fn toggle_triple_click() -> Result<(), String> {
    let hwnd = *TRAY_HWND.get().ok_or("Окно E Voice недоступно.")?;
    if !float::available() {
        return Err("Плавающий микрофон недоступен.".into());
    }
    let current = triple_click_enabled();
    let mut options = settings::load();
    options.triple_click = !current;
    if !current {
        enable_triple_click(hwnd)?;
    }
    settings::save(&options).map_err(|error| format!("Не удалось сохранить настройку. {error}"))?;
    SUMMON_WHEN_VISIBLE.store(options.triple_click, Ordering::Release);
    settings_dialog::refresh();
    Ok(())
}

pub(crate) fn run_command(id: usize) {
    match id {
        ID_DICTATE => toggle_dictation(),
        ID_SETTINGS => settings_dialog::show(),
        ID_HOTKEY_SETTINGS => settings_dialog::show_hotkey(),
        ID_INSTALL => do_install(),
        ID_TRIPLE_CLICK => {
            if let Err(error) = toggle_triple_click() {
                report_dictation_error(error);
            }
        }
        ID_SHOW_TEXT => {
            let text = last_text();
            if text.is_empty() {
                crate::popup::show_notice("Пока нет распознанного текста.");
            } else {
                crate::popup::show(&text);
            }
        }
        ID_TOGGLE_FLOAT if TRAY_READY.load(Ordering::Acquire) => {
            float::set_visible(!float::visible())
        }
        ID_EXIT => {
            if let Some(&hwnd) = TRAY_HWND.get() {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
        _ => {}
    }
}

/// Переключает диктовку: первое нажатие — старт, второе — остановка.
pub(crate) fn toggle_dictation() {
    if SHUTTING_DOWN.load(Ordering::Acquire) {
        return;
    }
    match SESSION.state() {
        DictationState::Ready => start_dictation(),
        DictationState::Recording => {
            if !STOP.load(Ordering::Acquire) {
                let target = text_insert::begin_dictation_target();
                *STOP_TARGET.lock().expect("stop target") = target;
                STOP.store(true, Ordering::Release);
            }
        }
        DictationState::Decoding => {}
    }
}

fn start_dictation() {
    let Some(recognizer) = RECOGNIZER.get().cloned() else {
        return;
    };
    if !SESSION.start() {
        return;
    }
    STOP_TARGET.lock().expect("stop target").take();
    STOP.store(false, Ordering::Release);
    let browser = text_insert::warm_browser();
    refresh_ui();
    let worker = std::thread::spawn(move || {
        let _browser = browser;
        let result = record_and_decode(recognizer);
        if !SHUTTING_DOWN.load(Ordering::Acquire) {
            let pending = STOP_TARGET.lock().expect("stop target").take();
            let outcome = dictation::deliver(
                result,
                |text| clipboard::copy(TRAY_HWND.get().copied().unwrap_or_default(), text),
                |text, proof| {
                    if pending
                        .and_then(text_insert::PendingTarget::resolve)
                        .is_some_and(|field| {
                            text_insert::insert_dictation(&field, text, proof.copied()).is_ok()
                        })
                    {
                        dictation::Insertion::Inserted
                    } else if text_insert::no_active_field() {
                        dictation::Insertion::NoField
                    } else {
                        dictation::Insertion::Unconfirmed
                    }
                },
            );
            match outcome {
                dictation::Outcome::Transcript(text, fallback) => {
                    *LAST_TEXT.lock().expect("last text") = Some(text);
                    if let (Some(fallback), Some(hwnd)) = (fallback, TRAY_HWND.get()) {
                        let in_clipboard = matches!(fallback, dictation::Fallback::InClipboard);
                        let _ = unsafe {
                            PostMessageW(
                                *hwnd,
                                WM_SHOW_POPUP,
                                WPARAM(usize::from(in_clipboard)),
                                LPARAM(0),
                            )
                        };
                    }
                }
                dictation::Outcome::Notice(msg) => report_dictation_error(msg),
            }
        }
        SESSION.finish();
        refresh_ui();
    });
    let mut workers = DICTATION_WORKERS.lock().expect("dictation workers");
    workers.retain(|worker| !worker.is_finished());
    workers.push(worker);
}

fn refresh_ui() {
    float::dictation_changed();
    settings_dialog::refresh();
}

fn report_dictation_error(message: String) {
    *LAST_ERROR.lock().expect("last error") = Some(message);
    if let Some(hwnd) = TRAY_HWND.get() {
        let _ = unsafe { PostMessageW(*hwnd, WM_SHOW_ERROR, WPARAM(0), LPARAM(0)) };
    }
}

/// Не возвращаем кнопку в готовность до конца доставки предыдущей фразы.
fn record_and_decode(recognizer: Arc<OfflineRecognizer>) -> Result<String, String> {
    let mut recorder = audio::Recorder::start(&settings::load().microphone)?;
    let rate = recorder.rate;
    let deadline = Instant::now() + MAX_DICTATION;
    while !STOP.load(Ordering::Acquire) && !recorder.is_failed() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let samples = recorder.stop();
    SESSION.processing();
    refresh_ui();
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
            TRAY_READY.store(wparam.0 != 0, Ordering::Release);
            if wparam.0 == 0 {
                float::set_visible(true);
                let _ = SetTimer(hwnd, TRAY_RETRY_TIMER, 1500, None);
            }
            LRESULT(0)
        }
        _ if TASKBAR_CREATED.get() == Some(&msg) => {
            TRAY_READY.store(false, Ordering::Release);
            request_tray_icon(hwnd);
            LRESULT(0)
        }
        WM_TRAY => {
            match lparam.0 as u32 {
                WM_RBUTTONUP => show_controls_menu(None),
                WM_LBUTTONUP => toggle_dictation(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_SUMMON_FLOAT => {
            if triple_click_enabled() || !float::visible() {
                float::summon_at(POINT {
                    x: wparam.0 as i32,
                    y: lparam.0 as i32,
                });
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
            crate::popup::show_fallback(&text, wparam.0 != 0);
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
            run_command(wparam.0 & 0xffff);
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

unsafe fn show_system_menu(hwnd: HWND) {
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
    CLICK_GESTURE.lock().expect("gesture").take();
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
