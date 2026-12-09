//! Жизненный цикл одной диктовки. Не открывает устройства и не хранит речь на диске.
use std::sync::atomic::{AtomicU8, Ordering};

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Ready,
    Recording,
    Decoding,
}

pub(crate) struct Session(AtomicU8);
impl Session {
    pub(crate) const fn new() -> Self {
        Self(AtomicU8::new(State::Ready as u8))
    }
    pub(crate) fn state(&self) -> State {
        match self.0.load(Ordering::Acquire) {
            0 => State::Ready,
            1 => State::Recording,
            _ => State::Decoding,
        }
    }
    pub(crate) fn start(&self) -> bool {
        self.0
            .compare_exchange(
                State::Ready as u8,
                State::Recording as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
    pub(crate) fn processing(&self) {
        self.0.store(State::Decoding as u8, Ordering::Release);
    }
    pub(crate) fn finish(&self) {
        self.0.store(State::Ready as u8, Ordering::Release);
    }
}

/// Publish the phrase before attempting insertion. A failed automatic insertion
/// still leaves a pasteable phrase. Silent/failed recordings leave the clipboard alone.
pub(crate) enum Outcome {
    Transcript(String, Option<Fallback>),
    Notice(String),
}

pub(crate) enum Fallback {
    InClipboard,
    NeedsCopy,
}

pub(crate) enum Insertion {
    Inserted,
    NoField,
    Unconfirmed,
}

pub(crate) fn deliver<T>(
    result: Result<String, String>,
    copy: impl FnOnce(&str) -> Result<T, String>,
    insert: impl FnOnce(&str, Option<&T>) -> Insertion,
) -> Outcome {
    let text = match result {
        Err(e) => return Outcome::Notice(e),
        Ok(text) if text.trim().is_empty() => {
            return Outcome::Notice(
                "Речь не распознана. Проверьте микрофон и попробуйте ещё раз.".into(),
            );
        }
        Ok(text) => text,
    };
    let payload = format!("{text} ");
    let clipboard = copy(&payload);
    let fallback = match insert(&payload, clipboard.as_ref().ok()) {
        Insertion::NoField if clipboard.is_ok() => Some(Fallback::InClipboard),
        Insertion::NoField => Some(Fallback::NeedsCopy),
        Insertion::Inserted | Insertion::Unconfirmed => None,
    };
    Outcome::Transcript(text, fallback)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_overlap_until_delivery_finishes() {
        let s = Session::new();
        assert!(s.start());
        assert!(!s.start());
        s.processing();
        assert_eq!(s.state(), State::Decoding);
        assert!(!s.start());
        s.finish();
        assert!(s.start());
    }
    #[test]
    fn empty_and_capture_errors_never_insert() {
        for r in [Ok("  ".to_string()), Err("нет микрофона".into())] {
            assert!(matches!(
                deliver::<()>(
                    r,
                    |_| panic!("unexpected copy"),
                    |_, _| panic!("unexpected insertion")
                ),
                Outcome::Notice(_)
            ));
        }
    }
    #[test]
    fn no_editable_field_opens_the_preview_with_the_copied_phrase() {
        let mut calls = 0;
        let out = deliver(
            Ok("Фраза".into()),
            |text| {
                assert_eq!(text, "Фраза ");
                Ok(42)
            },
            |text, clipboard| {
                calls += 1;
                assert_eq!(text, "Фраза ");
                assert_eq!(clipboard, Some(&42));
                Insertion::NoField
            },
        );
        assert_eq!(calls, 1);
        assert!(matches!(out, Outcome::Transcript(s, Some(Fallback::InClipboard)) if s == "Фраза"));
    }

    #[test]
    fn no_editable_field_with_busy_clipboard_offers_manual_copy() {
        let out = deliver::<()>(
            Ok("Фраза".into()),
            |_| Err("занят".into()),
            |text, proof| {
                assert_eq!(text, "Фраза ");
                assert!(proof.is_none());
                Insertion::NoField
            },
        );
        assert!(matches!(out, Outcome::Transcript(s, Some(Fallback::NeedsCopy)) if s == "Фраза"));
    }

    #[test]
    fn an_unconfirmed_insertion_does_not_open_the_preview() {
        let out = deliver(
            Ok("Фраза".into()),
            |_| Ok(()),
            |_, _| Insertion::Unconfirmed,
        );
        assert!(matches!(out, Outcome::Transcript(s, None) if s == "Фраза"));
    }
    /// Ручной/CI-тест требует полной модели. Ни окна, ни устройство ввода не открываются.
    #[test]
    #[ignore = "нужна модель GigaAM и EVOICE_TEST_MODEL_DIR"]
    fn fixture_decode_and_delivery() {
        let dir = std::env::var_os("EVOICE_TEST_MODEL_DIR").expect("укажите каталог модели");
        let rec = crate::config::build_recognizer(std::path::Path::new(&dir)).unwrap();
        let wav = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/russian-example.wav");
        let (samples, rate) = crate::wav::read_wav_mono(&wav).unwrap();
        let full = crate::engine::transcribe(&rec, &samples, rate as i32);
        assert!(full.to_lowercase().contains("лукоморья"));
        // Отсчёт после загрузки модели. Это время до тестового получателя, не GUI-метрика.
        let clip = &samples[..rate as usize * 3];
        for i in 1..=3 {
            let start = std::time::Instant::now();
            let text = crate::engine::transcribe(&rec, clip, rate as i32);
            assert!(
                text.to_lowercase().contains("похвал"),
                "не совпала контрольная фраза"
            );
            let original = text.clone();
            let mut sink = String::new();
            let outcome = deliver(
                Ok(text),
                |_| Ok(()),
                |s, _| {
                    sink.push_str(s);
                    Insertion::Inserted
                },
            );
            assert_eq!(sink, format!("{original} "));
            assert!(matches!(outcome, Outcome::Transcript(s, None) if s == original));
            println!(
                "контрольный WAV, 3 секунды, проход {i}: {} мс до тестового получателя",
                start.elapsed().as_millis()
            );
        }
    }
    #[test]
    fn successful_delivery_keeps_last_text() {
        let out = deliver(
            Ok("Проверка".into()),
            |_| Ok(()),
            |s, _| {
                assert_eq!(s, "Проверка ");
                Insertion::Inserted
            },
        );
        assert!(matches!(out, Outcome::Transcript(s, None) if s == "Проверка"));
    }
}
