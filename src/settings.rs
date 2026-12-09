use std::path::PathBuf;

use crate::audio::InputDevice;

pub const DEFAULT_HOTKEY: &str = "Ctrl+Alt+Space";

const MOD_CTRL: u32 = 0x0002;
const MOD_ALT: u32 = 0x0001;
const MOD_SHIFT: u32 = 0x0004;
const MOD_WIN: u32 = 0x0008;
const MOD_NOREPEAT: u32 = 0x4000;

#[derive(Clone)]
pub struct Settings {
    pub hotkey_modifiers: u32,
    pub hotkey_vk: u16,
    pub hotkey_label: String,
    pub model_dir: Option<PathBuf>,
    pub triple_click: bool,
    pub auto_hide_microphone: bool,
    pub microphone: InputDevice,
}

impl Default for Settings {
    fn default() -> Self {
        let (mods, vk, label) = parse_hotkey(DEFAULT_HOTKEY).expect("default hotkey");
        Settings {
            hotkey_modifiers: mods,
            hotkey_vk: vk,
            hotkey_label: label,
            model_dir: None,
            triple_click: true,
            auto_hide_microphone: true,
            microphone: InputDevice::default(),
        }
    }
}

/// Читает настройки из файла рядом с exe; при отсутствии — значения по умолчанию.
pub fn load() -> Settings {
    std::fs::read_to_string(config_path())
        .map(|content| parse_settings(&content))
        .unwrap_or_default()
}

fn parse_settings(content: &str) -> Settings {
    let mut s = Settings::default();
    for (key, value) in content
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
    {
        let value = value.trim();
        match key.trim() {
            "hotkey" => {
                if let Ok((mods, vk, label)) = parse_hotkey(value) {
                    s.hotkey_modifiers = mods;
                    s.hotkey_vk = vk;
                    s.hotkey_label = label;
                }
            }
            "triple_click" => match value {
                "true" => s.triple_click = true,
                "false" => s.triple_click = false,
                _ => {}
            },
            "auto_hide_microphone" => match value {
                "true" => s.auto_hide_microphone = true,
                "false" => s.auto_hide_microphone = false,
                _ => {}
            },
            "microphone_id" => s.microphone.id = value.to_owned(),
            "microphone_name" => s.microphone.name = value.to_owned(),
            "model_dir" => s.model_dir = (!value.is_empty()).then(|| PathBuf::from(value)),
            _ => {}
        }
    }
    s
}

fn encode_settings(s: &Settings) -> String {
    let model = s
        .model_dir
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!(
        "hotkey = {}\nmodel_dir = {}\ntriple_click = {}\nauto_hide_microphone = {}\nmicrophone_id = {}\nmicrophone_name = {}\n",
        s.hotkey_label, model, s.triple_click, s.auto_hide_microphone, s.microphone.id, s.microphone.name
    )
}

pub fn save(s: &Settings) -> Result<(), String> {
    let content = encode_settings(s);
    let path = config_path();
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result =
        std::fs::write(&temporary, content).and_then(|()| std::fs::rename(&temporary, &path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map_err(|e| e.to_string())
}

pub fn config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("evoice.cfg")))
        .unwrap_or_else(|| PathBuf::from("evoice.cfg"))
}

/// Каталог модели по умолчанию — рядом с исполняемым файлом.
pub fn default_model_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("models").join("gigaam-v3")))
        .unwrap_or_else(|| PathBuf::from("models/gigaam-v3"))
}

/// Разбирает строку вида "Ctrl+Alt+Space" в (модификаторы, VK-код, каноничная подпись).
pub fn parse_hotkey(name: &str) -> Result<(u32, u16, String), String> {
    let parts: Vec<&str> = name
        .split('+')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("Введите сочетание клавиш".to_string());
    }
    let mut mods = 0u32;
    let mut key: Option<u16> = None;
    for part in &parts {
        let lower = part.to_ascii_lowercase();
        let flag = match lower.as_str() {
            "ctrl" | "control" => Some(MOD_CTRL),
            "alt" => Some(MOD_ALT),
            "shift" => Some(MOD_SHIFT),
            "win" | "windows" | "super" => Some(MOD_WIN),
            _ => None,
        };
        if let Some(f) = flag {
            mods |= f;
        } else if let Some(vk) = key_name_to_vk(part) {
            if key.is_some() {
                return Err("Укажите только одну основную клавишу".to_string());
            }
            key = Some(vk);
        } else {
            return Err(format!("Неизвестная клавиша: «{part}»"));
        }
    }
    let key = key.ok_or_else(|| "Укажите основную клавишу (например Space или F9)".to_string())?;
    mods |= MOD_NOREPEAT;
    Ok((mods, key, format_hotkey(mods, key)))
}

fn format_hotkey(mods: u32, vk: u16) -> String {
    let mut parts = Vec::new();
    if mods & MOD_CTRL != 0 {
        parts.push("Ctrl".to_string());
    }
    if mods & MOD_ALT != 0 {
        parts.push("Alt".to_string());
    }
    if mods & MOD_SHIFT != 0 {
        parts.push("Shift".to_string());
    }
    if mods & MOD_WIN != 0 {
        parts.push("Win".to_string());
    }
    parts.push(vk_to_key_name(vk));
    parts.join("+")
}

fn key_name_to_vk(name: &str) -> Option<u16> {
    let lower = name.to_ascii_lowercase();
    if lower.len() == 1 {
        let c = lower.chars().next().unwrap();
        if c.is_ascii_alphabetic() {
            return Some(c.to_ascii_uppercase() as u16);
        }
        if c.is_ascii_digit() {
            return Some(c as u16);
        }
    }
    match lower.as_str() {
        "space" => Some(0x20),
        "backspace" => Some(0x08),
        "tab" => Some(0x09),
        "enter" | "return" => Some(0x0D),
        "esc" | "escape" => Some(0x1B),
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        "insert" => Some(0x2D),
        "delete" | "del" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        _ => {
            if let Some(n) = lower.strip_prefix('f') {
                if let Ok(num) = n.parse::<u16>() {
                    if (1..=24).contains(&num) {
                        return Some(0x6F + num);
                    }
                }
            }
            None
        }
    }
}

fn vk_to_key_name(vk: u16) -> String {
    match vk {
        0x20 => "Space".to_string(),
        0x08 => "Backspace".to_string(),
        0x09 => "Tab".to_string(),
        0x0D => "Enter".to_string(),
        0x1B => "Esc".to_string(),
        0x25 => "Left".to_string(),
        0x26 => "Up".to_string(),
        0x27 => "Right".to_string(),
        0x28 => "Down".to_string(),
        0x2D => "Insert".to_string(),
        0x2E => "Delete".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => format!("VK{:X}", vk),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkey_parses() {
        let (mods, vk, label) = parse_hotkey(DEFAULT_HOTKEY).expect("default hotkey");
        assert_eq!(mods, 0x0002 | 0x0001 | 0x4000, "Ctrl+Alt+NoRepeat");
        assert_eq!(vk, 0x20, "Space");
        assert_eq!(label, "Ctrl+Alt+Space");
    }

    #[test]
    fn function_key_parses() {
        let (mods, vk, label) = parse_hotkey("F9").expect("F9");
        assert_eq!(mods, 0x4000, "только NoRepeat");
        assert_eq!(vk, 0x78, "F9 = 0x78");
        assert_eq!(label, "F9");
    }

    #[test]
    fn letter_with_modifiers_parses() {
        let (mods, vk, label) = parse_hotkey("Ctrl+Shift+K").expect("Ctrl+Shift+K");
        assert_eq!(mods, 0x0002 | 0x0004 | 0x4000);
        assert_eq!(vk, 0x4B, "'K'");
        assert_eq!(label, "Ctrl+Shift+K");
    }

    #[test]
    fn win_key_parses() {
        let (mods, vk, _) = parse_hotkey("Win+S").expect("Win+S");
        assert_eq!(mods, 0x0008 | 0x4000);
        assert_eq!(vk, 0x53, "'S'");
    }

    #[test]
    fn empty_input_is_error() {
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("  ").is_err());
    }

    #[test]
    fn modifier_only_is_error() {
        assert!(parse_hotkey("Ctrl").is_err());
        assert!(parse_hotkey("Ctrl+Alt").is_err());
    }

    #[test]
    fn two_keys_is_error() {
        assert!(parse_hotkey("Ctrl+A+B").is_err());
    }

    #[test]
    fn unknown_key_is_error() {
        assert!(parse_hotkey("Bogus").is_err());
        assert!(parse_hotkey("Ctrl+Bogus").is_err());
    }

    #[test]
    fn roundtrip_default_settings() {
        let s = Settings::default();
        let (mods, vk, label) = parse_hotkey(&s.hotkey_label).expect("label");
        assert_eq!((s.hotkey_modifiers, s.hotkey_vk), (mods, vk));
        assert_eq!(label, s.hotkey_label);
    }

    #[test]
    fn microphone_settings_roundtrip_and_default_for_old_configs() {
        assert!(Settings::default().auto_hide_microphone);
        let old = parse_settings("hotkey = F9\ntriple_click = false\n");
        assert!(old.auto_hide_microphone);
        assert!(parse_settings("auto_hide_microphone = typo").auto_hide_microphone);
        assert_eq!(old.microphone, InputDevice::default());

        let selected = Settings {
            microphone: InputDevice {
                id: "wasapi:{endpoint-id}".into(),
                name: "Микрофон (USB = Audio)".into(),
            },
            auto_hide_microphone: false,
            ..old
        };
        let restored = parse_settings(&encode_settings(&selected));
        assert!(!restored.auto_hide_microphone);
        assert_eq!(restored.microphone, selected.microphone);
        assert!(!restored.triple_click);
        assert_eq!(restored.hotkey_label, "F9");
    }

    #[test]
    fn triple_click_defaults_to_enabled_for_old_and_new_configs() {
        assert!(Settings::default().triple_click);
        let old = parse_settings("hotkey = Ctrl+F9\nmodel_dir = custom\n");
        assert!(old.triple_click);
        assert_eq!(old.hotkey_label, "Ctrl+F9");
        assert_eq!(old.model_dir, Some(PathBuf::from("custom")));
        assert!(parse_settings("triple_click = typo").triple_click);
        assert!(!parse_settings("triple_click = false").triple_click);
    }
}
