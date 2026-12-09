mod audio;
mod autostart;
mod branding;
mod clipboard;
mod config;
mod control_menu;
mod dictation;
mod engine;
mod float;
mod gui;
mod install;
mod mouse_gesture;
mod popup;
mod segmentation;
mod settings;
mod settings_dialog;
mod text_insert;
mod ui_theme;
mod wav;

use std::env;
use std::path::PathBuf;
use std::time::Duration;

use windows::Win32::System::Console::FreeConsole;

fn main() {
    let args: Vec<String> = env::args().collect();
    let at_logon = args.get(1).is_some_and(|arg| arg == autostart::LOGON_ARG);
    if args.len() < 2 || at_logon {
        // Обычный запуск и запуск при входе открывают один и тот же интерфейс.
        unsafe {
            let _ = FreeConsole();
        }
        if let Err(e) = gui::run(None, at_logon) {
            gui::show_error_box(&e);
            std::process::exit(1);
        }
        return;
    }
    match args[1].as_str() {
        "-V" | "--version" => println!("EVoice {}", env!("CARGO_PKG_VERSION")),
        "transcribe" => cmd_transcribe(&args),
        "dict" => cmd_dict(&args),
        "devices" => audio::list_input_devices(),
        "type" => cmd_type(&args),
        "keyevents" => cmd_keyevents(&args),
        "gui" => cmd_gui(&args),
        "install" => cmd_install(&args),
        _ => {
            usage();
            std::process::exit(2);
        }
    }
}

fn usage() {
    eprintln!("использование:");
    eprintln!("  evoice --version");
    eprintln!("  evoice transcribe <wav-файл> <каталог-модели>");
    eprintln!("  evoice dict <каталог-модели> [--seconds N]");
    eprintln!("  evoice devices");
    eprintln!("  evoice type <текст>");
    eprintln!("  evoice keyevents <текст>");
    eprintln!("  evoice gui [каталог-модели]");
    eprintln!("  evoice install [каталог-модели]");
}

fn cmd_transcribe(args: &[String]) {
    if args.len() != 4 {
        usage();
        std::process::exit(2);
    }
    let wav_path = PathBuf::from(&args[2]);
    let model_dir = PathBuf::from(&args[3]);

    // Читаем WAV сами (сведение стерео к моно, проверка PCM16).
    let (samples, rate) = match wav::read_wav_mono(&wav_path) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let recognizer = match config::build_recognizer(&model_dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let text = engine::transcribe(&recognizer, &samples, rate as i32);
    println!("{text}");
}

fn cmd_dict(args: &[String]) {
    if args.len() < 3 {
        usage();
        std::process::exit(2);
    }
    let model_dir = PathBuf::from(&args[2]);
    let mut seconds: u64 = 10;
    if args.len() >= 5 && args[3] == "--seconds" {
        match args[4].parse::<u64>() {
            Ok(n) => seconds = n.min(600),
            Err(_) => {
                eprintln!("неверное значение --seconds: {}", args[4]);
                std::process::exit(2);
            }
        }
    }

    let recognizer = match config::build_recognizer(&model_dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let mut recorder = match audio::Recorder::start(&settings::load().microphone) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("не удалось запустить захват микрофона: {e}");
            std::process::exit(1);
        }
    };
    let rate = recorder.rate;
    eprintln!("запись {seconds} с при {rate} Гц… (Ctrl+C для остановки)");
    std::thread::sleep(Duration::from_secs(seconds));
    let samples = recorder.stop();
    let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    eprintln!("записано {} сэмплов, пик {:.4}", samples.len(), peak);
    let text = engine::transcribe(&recognizer, &samples, rate as i32);
    println!("{text}");
}

fn cmd_type(args: &[String]) {
    if args.len() < 3 {
        usage();
        std::process::exit(2);
    }
    let text = args[2..].join(" ");
    if let Err(e) =
        text_insert::capture_target().and_then(|t| text_insert::insert_text_into(&t, &text))
    {
        eprintln!("ввод не выполнен: {e}");
        std::process::exit(1);
    }
}

fn cmd_keyevents(args: &[String]) {
    if args.len() < 3 {
        usage();
        std::process::exit(2);
    }
    let text = args[2..].join(" ");
    for (scan, vk, flags) in text_insert::text_key_events(&text) {
        println!("{vk:04X} {scan:04X} {flags:04X}");
    }
}

fn cmd_gui(args: &[String]) {
    let cli_model = args.get(2).map(PathBuf::from);
    if let Err(e) = gui::run(cli_model.as_deref(), false) {
        eprintln!("ошибка GUI: {e}");
        std::process::exit(1);
    }
}

fn cmd_install(args: &[String]) {
    let exe = std::env::current_exe().expect("путь к исполняемому файлу");
    let model_dir = args.get(2).map(PathBuf::from).unwrap_or_else(|| {
        exe.parent()
            .map(|p| p.join("models").join("gigaam-v3"))
            .unwrap_or_else(|| PathBuf::from("models/gigaam-v3"))
    });
    if let Err(e) = install::install(&exe, &model_dir) {
        eprintln!("ошибка установки: {e}");
        std::process::exit(1);
    }
}
