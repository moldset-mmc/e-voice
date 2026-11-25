use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sherpa_onnx::OfflineRecognizer;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    NOTIFY_ICON_DATA_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetWindowThreadProcessId, LoadCursorW, LoadIconW,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    TrackPopupMenuEx, TranslateMessage, EVENT_SYSTEM_FOREGROUND, IDC_ARROW, IDI_APPLICATION,
    MB_ICONERROR, MB_OK, MESSAGEBOX_STYLE, MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WM_APP,
    WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};

use crate::{audio, config, engine, float, settings, text_insert};

const HOTKEY_ID: i32 = 1;
const TRAY_ID: u32 = 1;
const WM_TRAY: u32 = WM_APP + 1;
const WM_SHOW_POPUP: u32 = WM_APP + 2;
const WM_SHOW_ERROR: u32 = WM_APP + 3;
const ID_DICTATE: usize = 1001;
const ID_SETTINGS: usize = 1002;
const ID_INSTALL: usize = 1003;
const ID_EXIT: usize = 1004;
const ID_SHOW_TEXT: usize = 1005;

//: Максимальная длительность одной диктовки (как в speech_engine.py) — 10 минут.
const MAX_DICTATION: Duration = Duration::from_secs(600);

static RECOGNIZER: OnceLock<Arc<OfflineRecognizer>> = OnceLock::new();
static RECORDING: AtomicBool = AtomicBool::new(false);
static DECODING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);
static DECODE_LOCK: Mutex<()> = Mutex::new(());
static TRAY_HWND: OnceLock<HWND> = OnceLock::new();
static LAST_TEXT: Mutex<Option<String>> = Mutex::new(None);
static MODEL_DIR: OnceLock<PathBuf> = OnceLock::new();
static CURRENT_HOTKEY: Mutex<Option<(u32, u16)>> = Mutex::new(None);
static LAST_TARGET: Mutex<Option<HWND>> = Mutex::new(None);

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
        let class = w!("EVoiceTray");
        let hinstance = HINSTANCE(GetModuleHandleW(None).map_err(|e| e.to_string())?.0);

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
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

        // Сначала интерфейс: трей и плавающая кнопка — независимо от горячей клавиши.
        // Отказ добавления иконки в трей НЕ фатален: кнопка и клавиша продолжают работать.
        if let Err(e) = add_tray_icon(hwnd) {
            eprintln!("[tray] {e}");
        }
        let _ = float::create(hinstance);

        // Глобальная горячая клавиша из настроек (по умолчанию Ctrl+Alt+Space).
        // При конфликте программа продолжает работать (без клавиши) — настройки доступны из трея.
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
        if !hotkey_ok {
            // Предупреждение покажем после запуска цикла сообщений, не блокируя интерфейс.
            *LAST_ERROR.lock().expect("last error") = Some(
                "Горячая клавиша занята другой программой.\n\nПрограмма запущена, но диктовка по клавише недоступна. Откройте меню трея → «Настройки…» и выберите другое сочетание.".to_string(),
            );
            let _ = PostMessageW(hwnd, WM_SHOW_ERROR, WPARAM(0), LPARAM(0));
        }

        // Отслеживаем последнее внешнее окно переднего плана (цель вставки).
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        let mut msg = MSG::default();
        loop {
            let res = GetMessageW(&mut msg, None, 0, 0);
            if res.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }

        cleanup(hwnd, hook);
        Ok(())
    }
}

/// Диагностический журнал диктовки. Пишем РЯДОМ С EXE (гарантированно доступно),
/// с запасным вариантом во временный каталог.
pub(crate) fn log_line(msg: &str) {
    use std::io::Write;
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("evoice.log"));
        }
    }
    candidates.push(std::env::temp_dir().join("evoice.log"));
    for path in candidates {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = writeln!(f, "{}", msg);
            break;
        }
    }
}

/// Переключает диктовку: первое нажатие — старт, второе — остановка.
pub(crate) fn toggle_dictation() {
    if RECORDING.load(Ordering::SeqCst) {
        STOP.store(true, Ordering::SeqCst);
        eprintln!("[dict] остановка записи…");
    } else {
        start_dictation();
    }
}

/// Считается ли окно нашим собственным (трей, кнопка, popup, настройки).
fn is_own_window(hwnd: HWND) -> bool {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == std::process::id()
    }
}

/// Следит за сменой переднего окна и запоминает последнее ВНЕШНЕЕ окно — цель вставки.
unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.0 != 0 && !is_own_window(hwnd) {
        *LAST_TARGET.lock().expect("target") = Some(hwnd);
    }
}

fn start_dictation() {
    let Some(recognizer) = RECOGNIZER.get().cloned() else {
        eprintln!("[dict] модель не загружена");
        return;
    };
    // Цель: переднее окно, если оно внешнее; иначе — последнее известное внешнее.
    let mut target = text_insert::foreground();
    if target.0 == 0 || is_own_window(target) {
        target = LAST_TARGET.lock().expect("target").unwrap_or_default();
    }
    if target.0 == 0 {
        log_line("start: НЕТ ЦЕЛИ для вставки");
        return;
    }
    log_line(&format!("start: target={:?}", target));

    RECORDING.store(true, Ordering::SeqCst);
    STOP.store(false, Ordering::SeqCst);
    float::set_recording(true);
    eprintln!("[dict] запись начата…");

    std::thread::spawn(move || {
        let text = record_and_decode(recognizer);
        match text {
            Ok(text) if text.is_empty() => {
                // Не блокируем интерфейс модальным окном: показываем сообщение в popup.
                *LAST_TEXT
                    .lock()
                    .expect("last text") = Some(
                    "Речь не распознана. Говорите ближе к микрофону и проверьте, что он не выключен."
                        .to_string(),
                );
                if let Some(tray) = TRAY_HWND.get() {
                    let _ = unsafe { PostMessageW(*tray, WM_SHOW_POPUP, WPARAM(0), LPARAM(0)) };
                }
            }
            Ok(text) => {
                log_line(&format!("decode: text_len={} «{}»", text.len(), text));
                // Всегда сохраняем последнюю фразу — её можно открыть из меню трея.
                *LAST_TEXT.lock().expect("last text") = Some(text.clone());
                // Пробел в конце — разделитель, чтобы следующая фраза не склеивалась (как в Python).
                let with_sep = format!("{text} ");
                if let Err(e) = text_insert::insert_text_into(target, &with_sep) {
                    log_line(&format!("insert: ОШИБКА {e}"));
                    // Вставка не удалась — показываем текст в popup, чтобы не потерять.
                    if let Some(tray) = TRAY_HWND.get() {
                        let _ = unsafe { PostMessageW(*tray, WM_SHOW_POPUP, WPARAM(0), LPARAM(0)) };
                    }
                    eprintln!("[dict] вставка не удалась ({e}) — текст показан в окне");
                } else {
                    log_line("insert: OK");
                }
            }
            Err(e) => {
                // Ошибку микрофона показываем пользователю в окне.
                *LAST_ERROR.lock().expect("last error") = Some(e);
                if let Some(tray) = TRAY_HWND.get() {
                    let _ = unsafe { PostMessageW(*tray, WM_SHOW_ERROR, WPARAM(0), LPARAM(0)) };
                }
            }
        }
    });
}

/// Записывает до сигнала остановки (или до 10 минут), затем декодирует.
/// Состояния разделены: RECORDING снимается по окончании захвата, DECODING — по окончании
/// распознавания, поэтому следующую фразу можно начинать, пока идёт расшифровка.
fn record_and_decode(recognizer: Arc<OfflineRecognizer>) -> Result<String, String> {
    let mut recorder = match audio::Recorder::start() {
        Ok(r) => r,
        Err(e) => {
            // Открытие микрофона не удалось — снимаем состояние записи,
            // чтобы следующее нажатие могло начать новую запись.
            RECORDING.store(false, Ordering::SeqCst);
            float::set_recording(false);
            return Err(e);
        }
    };
    let rate = recorder.rate;

    let deadline = Instant::now() + MAX_DICTATION;
    while !STOP.load(Ordering::SeqCst) && !recorder.is_failed() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }

    // Захват окончен — новую запись можно начинать.
    RECORDING.store(false, Ordering::SeqCst);
    float::set_recording(false);
    DECODING.store(true, Ordering::SeqCst);

    let result = if let Some(err) = recorder.take_error() {
        log_line(&format!("capture error: {err}"));
        Err(format!("Микрофон отключился: {err}"))
    } else {
        let samples = recorder.stop();
        let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        log_line(&format!(
            "capture: samples={} sec={:.2} peak={:.4}",
            samples.len(),
            samples.len() as f32 / rate as f32,
            peak
        ));
        if (samples.len() as u32) < rate / 5 {
            Ok(String::new())
        } else {
            // Декоды сериализуем: распознаватель один на все потоки.
            let _guard = DECODE_LOCK.lock().expect("decode lock");
            Ok(engine::transcribe(
                recognizer.as_ref(),
                &samples,
                rate as i32,
            ))
        }
    };

    DECODING.store(false, Ordering::SeqCst);
    result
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
        WM_TRAY => {
            match lparam.0 as u32 {
                WM_RBUTTONUP => unsafe { show_tray_menu(hwnd) },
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
            crate::popup::show(&text);
            LRESULT(0)
        }
        WM_SHOW_ERROR => {
            let msg = LAST_ERROR
                .lock()
                .expect("last error")
                .clone()
                .unwrap_or_default();
            if !msg.is_empty() {
                show_error_box(&msg);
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
                        show_error_box("Пока нет распознанного текста.");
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
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let menu = match CreatePopupMenu() {
        Ok(m) => m,
        Err(_) => return,
    };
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
    let _ = DestroyMenu(menu);
}

/// Окно трея (для пересылки команд от кнопки, если иконка трея недоступна).
pub(crate) fn tray_hwnd() -> Option<HWND> {
    TRAY_HWND.get().copied()
}

/// Показывает контекстное меню у плавающей кнопки (правый клик).
/// Команда уходит в окно трея — там вся логика.
pub(crate) fn show_float_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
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
        let _ = DestroyMenu(menu);
    }
}

unsafe fn add_tray_icon(hwnd: HWND) -> Result<(), String> {
    let icon = LoadIconW(None, IDI_APPLICATION).map_err(|e| e.to_string())?;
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
    // Область уведомлений может быть не готова сразу после входа в систему —
    // повторяем несколько раз.
    for attempt in 0..6 {
        if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            return Ok(());
        }
        if attempt < 5 {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    Err("не удалось добавить иконку в трей".to_string())
}

unsafe fn cleanup(hwnd: HWND, hook: HWINEVENTHOOK) {
    STOP.store(true, Ordering::SeqCst);
    let _ = UnhookWinEvent(hook);
    let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}
