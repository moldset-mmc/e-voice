mod audio;
mod config;
mod engine;
mod segmentation;
mod text_insert;
mod gui;
mod popup;
mod float;
mod settings;
mod settings_dialog;
mod glass;
mod install;

use std::env;
use std::path::PathBuf;
use std::time::Duration;

use sherpa_onnx::Wave;
use windows::Win32::System::Console::FreeConsole;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        // Двойной щелчок по exe: запускаем GUI, прячем консольное окно.
        unsafe {
            let _ = FreeConsole();
        }
        if let Err(e) = gui::run(None) {
            gui::show_error_box(&e);
            std::process::exit(1);
        }
        return;
    }
    match args[1].as_str() {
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
    eprintln!("  evoice transcribe <wav-файл> <каталог-модели>");
    eprintln!("  evoice dict <каталог-модели> [--seconds N]");
    eprintln!("  evoice devices");
    eprintln!("  evoice type <текст>");
    eprintln!("  evoice keyevents <текст>");
    eprintln!("  evoice gui [каталог-модели]");
    eprintln!("  evoice install [каталог-модели]");
}

fn cmd_transcribe(args: &[String]) {
    if args.len() < 4 {
        usage();
        std::process::exit(2);
    }
    let wav_path = PathBuf::from(&args[2]);
    let model_dir = PathBuf::from(&args[3]);

    let wave = match Wave::read(&wav_path.to_string_lossy()) {
        Some(w) => w,
        None => {
            eprintln!("Не удалось прочитать WAV-файл: {}", wav_path.display());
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
    let text = engine::transcribe(&recognizer, wave.samples(), wave.sample_rate());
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
        seconds = args[4].parse().unwrap_or(10).min(600);
    }

    let recognizer = match config::build_recognizer(&model_dir) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let mut recorder = audio::Recorder::start().expect("не удалось запустить захват микрофона");
    let rate = recorder.rate;
    eprintln!("запись {seconds} с при {rate} Гц… (Ctrl+C для остановки)");
    std::thread::sleep(Duration::from_secs(seconds));
    let samples = recorder.stop();
    eprintln!("записано {} сэмплов", samples.len());
    let text = engine::transcribe(&recognizer, &samples, rate as i32);
    println!("{text}");
}

fn cmd_type(args: &[String]) {
    if args.len() < 3 {
        usage();
        std::process::exit(2);
    }
    let text = args[2..].join(" ");
    let hwnd = text_insert::foreground();
    if let Err(e) = text_insert::insert_text_into(hwnd, &text) {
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
    for (vk, scan, flags) in text_insert::text_key_events(&text) {
        println!("{vk:04X} {scan:04X} {flags:04X}");
    }
}

fn cmd_gui(args: &[String]) {
    let cli_model = args.get(2).map(|s| PathBuf::from(s));
    if let Err(e) = gui::run(cli_model.as_deref()) {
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
