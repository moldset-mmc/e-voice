use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow};

/// Порт text_key_events из windows_io.py: ввод UTF-16-юнитами, независимый от раскладки.
/// Возвращает тройки (wVk, wScan, dwFlags) для SendInput.
pub fn text_key_events(text: &str) -> Vec<(u16, u16, u32)> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut events = Vec::new();
    for ch in normalized.chars() {
        if ch == '\n' {
            events.push((0x0D, 0, 0));
            events.push((0x0D, 0, KEYEVENTF_KEYUP.0));
        } else {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf).iter().copied() {
                events.push((0, unit, KEYEVENTF_UNICODE.0));
                events.push((0, unit, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0));
            }
        }
    }
    events
}

/// Возвращает окно переднего плана.
pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

/// Печатает текст в заданное окно через SendInput (без буфера обмена).
pub fn insert_text_into(hwnd: HWND, text: &str) -> Result<(), String> {
    if hwnd.0 == 0 || !unsafe { IsWindow(hwnd) }.as_bool() {
        return Err("недействительное целевое окно".to_string());
    }
    let events = text_key_events(text);
    for chunk in events.chunks(256) {
        if unsafe { GetForegroundWindow() } != hwnd {
            return Err("окно изменилось во время ввода".to_string());
        }
        let inputs: Vec<INPUT> = chunk
            .iter()
            .map(|&(vk, scan, flags)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(vk),
                        wScan: scan,
                        dwFlags: KEYBD_EVENT_FLAGS(flags),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            })
            .collect();
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent != inputs.len() as u32 {
            return Err("Windows не разрешила ввод".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_letter_encodes_unicode_input() {
        // 'A' = U+0041: keydown с UNICODE, keyup с UNICODE|KEYUP.
        assert_eq!(
            text_key_events("A"),
            vec![
                (0, 0x41, KEYEVENTF_UNICODE.0),
                (0, 0x41, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0),
            ]
        );
    }

    #[test]
    fn newline_sends_enter() {
        assert_eq!(
            text_key_events("\n"),
            vec![(0x0D, 0, 0), (0x0D, 0, KEYEVENTF_KEYUP.0),]
        );
    }

    #[test]
    fn crlf_normalizes_to_one_newline() {
        assert_eq!(text_key_events("\r\n"), text_key_events("\n"));
    }

    #[test]
    fn cyrillic_encodes_utf16_units() {
        // «П» = U+041F, «р» = U+0440.
        assert_eq!(
            text_key_events("Пр"),
            vec![
                (0, 0x041F, KEYEVENTF_UNICODE.0),
                (0, 0x041F, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0),
                (0, 0x0440, KEYEVENTF_UNICODE.0),
                (0, 0x0440, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0),
            ]
        );
    }

    #[test]
    fn surrogate_pair_encodes_both_halves() {
        // 😀 = U+1F600 → суррогатная пара D83D DE00.
        let events = text_key_events("😀");
        assert_eq!(events.len(), 4, "два юнита × (вниз+вверх)");
        assert_eq!(events[0], (0, 0xD83D, KEYEVENTF_UNICODE.0));
        assert_eq!(
            events[1],
            (0, 0xD83D, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0)
        );
        assert_eq!(events[2], (0, 0xDE00, KEYEVENTF_UNICODE.0));
        assert_eq!(
            events[3],
            (0, 0xDE00, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0)
        );
    }
}
