use std::path::PathBuf;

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
}

impl Default for Settings {
    fn default() -> Self {
        let (mods, vk, label) = parse_hotkey(DEFAULT_HOTKEY).expect("default hotkey");
        Settings {
            hotkey_modifiers: mods,
            hotkey_vk: vk,
            hotkey_label: label,
            model_dir: None,
        }
    }
}

/// Читает настройки из файла рядом с exe; при отсутствии — значения по умолчанию.
pub fn load() -> Settings {
    let mut s = Settings::default();
    if let Ok(content) = std::fs::read_to_string(config_path()) {
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "hotkey" => {
                        if let Ok((mods, vk, label)) = parse_hotkey(v.trim()) {
                            s.hotkey_modifiers = mods;
                            s.hotkey_vk = vk;
                            s.hotkey_label = label;
                        }
                    }
                    "model_dir" => {
                        let v = v.trim();
                        s.model_dir = if v.is_empty() {
                            None
                        } else {
                            Some(PathBuf::from(v))
                        };
                    }
                    _ => {}
                }
            }
        }
    }
    s
}

pub fn save(s: &Settings) -> Result<(), String> {
    let model = s
        .model_dir
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let content = format!("hotkey = {}\nmodel_dir = {}\n", s.hotkey_label, model);
    std::fs::write(config_path(), content).map_err(|e| e.to_string())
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
}
