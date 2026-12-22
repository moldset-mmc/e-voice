//! Offline recognition, with the shared desktop 20-second segmentation.
#[path = "../../../src/segmentation.rs"]
mod segmentation;
#[path = "../../../linux/src/uzbek.rs"]
mod uzbek;
mod wav;

const RATE: usize = 16_000;
const MAX_SAMPLES: usize = RATE * 3600;
const FRAME: usize = RATE / 50;
const PAUSE: usize = 30; // 600 ms, evaluated in frames
const LANGS: [&str; 22] = [
    "auto", "ru", "en", "kk", "ky", "uz", "be", "fr", "es", "ba", "ka", "hy", "ro", "tk", "az",
    "tg", "de", "it", "nl", "pl", "pt", "tt",
];

fn load(path: &std::path::Path) -> Result<Vec<f32>, String> {
    wav::read_wav_mono(path).map(|(audio, _)| audio)
}

fn phrases(samples: &[f32], automatic: bool) -> Vec<&[f32]> {
    // Estimate a quiet threshold from the peak 20 ms RMS. Cap it to keep
    // soft words, and only cut after a sustained pause in automatic mode.
    let energy: Vec<_> = samples
        .chunks(FRAME)
        .map(|x| (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt())
        .collect();
    let peak = energy.iter().copied().fold(0.0f32, f32::max);
    if peak < 0.0005 {
        return vec![];
    }
    let mut local_peak = 0.0f32;
    let mut first = None;
    let mut last = 0;
    let mut parts = Vec::new();
    for (i, &rms) in energy.iter().enumerate() {
        // Reset after each pause. A loud preceding speaker must not mute
        // a quieter speaker later in the recording.
        if automatic {
            local_peak = local_peak.max(rms);
        }
        let floor = (local_peak * 0.035).clamp(0.00025, 0.006);
        if rms > floor {
            first.get_or_insert(i);
            last = i;
        }
        if (automatic && i >= last + PAUSE) || i + 1 == energy.len() {
            local_peak = 0.0;
            if let Some(start) = first.take() {
                // Preserve 200 ms around speech, exclude trailing clicks.
                if last + 1 - start >= 4 {
                    let begin = start.saturating_sub(10) * FRAME;
                    let end = ((last + 11) * FRAME).min(samples.len());
                    parts.extend(segmentation::segments(&samples[begin..end], RATE, 20));
                }
            }
        }
    }
    parts
}

fn decode(
    samples: &[f32],
    lang: &str,
    mut recognize: impl FnMut(&[f32], &str) -> Result<String, String>,
) -> Result<String, String> {
    if !LANGS.contains(&lang) {
        return Err("Unsupported language".into());
    }
    if samples.is_empty() || samples.len() > MAX_SAMPLES {
        return Err("Expected nonempty audio up to one hour".into());
    }
    let mut text = String::new();
    for part in phrases(samples, lang == "auto") {
        // A manual language keeps pauses. Long pauses can fill an entire
        // segment and otherwise produce spurious text, especially in Spanish.
        if !part.iter().any(|s| s.abs() >= 0.001) {
            continue;
        }
        let phrase = recognize(part, lang)?;
        let phrase = uzbek::normalize(&phrase, lang);
        for word in phrase.split_whitespace() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(word);
        }
    }
    Ok(text)
}

#[cfg(not(test))]
mod bridge;
#[cfg(test)]
mod tests {
    use super::*;
    fn mixed() -> Vec<f32> {
        [
            vec![0.1; RATE],
            vec![0.0; RATE],
            vec![0.08; RATE],
            vec![0.0; RATE],
            vec![0.22; RATE],
        ]
        .concat()
    }
    #[test]
    fn uzbek_context_does_not_leak_to_next_segment() {
        let mut phrases = ["Bugun o'rik", "O'Neill", "g'isht"].into_iter();
        let transcript =
            decode(&mixed(), "auto", |_, _| Ok(phrases.next().unwrap().into())).unwrap();
        assert_eq!(transcript, "Bugun oʻrik O'Neill g'isht");
    }

    #[test]
    fn variable_language_single_line() {
        let mut words = [" Bună\nziua ", "Hello", " Привет "].into_iter();
        let s = decode(&mixed(), "auto", |_, lang| {
            assert_eq!(lang, "auto");
            Ok(words.next().unwrap().into())
        })
        .unwrap();
        assert_eq!(s, "Bună ziua Hello Привет");
    }
    #[test]
    fn manual_language_keeps_pauses() {
        for lang in &LANGS[1..] {
            let mut count = 0;
            assert_eq!(
                decode(&mixed(), lang, |_, l| {
                    count += 1;
                    Ok(l.into())
                })
                .unwrap(),
                *lang
            );
            assert_eq!(count, 1);
        }
    }
    #[test]
    fn silence_and_impulse_do_not_invoke_recognizer() {
        let mut silent = vec![0.; RATE];
        assert!(phrases(&silent, true).is_empty());
        silent[RATE / 2] = 0.7;
        assert!(phrases(&silent, true).is_empty());
    }
    #[test]
    fn all_languages_skip_digital_silence_and_clicks() {
        let mut samples = vec![0.; RATE];
        for peak in [0, 33, 64, 128, 256, 512, 2048, 8192, 32767] {
            samples[RATE / 2] = peak as f32 / 32768.;
            for lang in LANGS {
                assert_eq!(
                    decode(&samples, lang, |_, _| panic!("inference: {lang}/{peak}")).unwrap(),
                    ""
                );
            }
        }
    }
    #[test]
    fn manual_span_skips_wholly_silent_segments_without_losing_speech() {
        let samples = [vec![0.1; RATE], vec![0.; RATE * 50], vec![0.1; RATE]].concat();
        assert_eq!(
            decode(&samples, "es", |part, _| {
                assert!(part.iter().any(|s| s.abs() > 0.01));
                Ok("voz".into())
            })
            .unwrap(),
            "voz voz"
        );
    }
    #[test]
    fn detector_keeps_quiet_microphone_at_the_peak_boundary() {
        for (level, expected) in [(32, ""), (33, "quiet")] {
            let samples = vec![level as f32 / 32768.; RATE];
            assert_eq!(
                decode(&samples, "auto", |_, _| Ok("quiet".into())).unwrap(),
                expected
            );
        }
    }
    #[test]
    fn language_codes_match_engine_slots() {
        let engine = include_str!("../../engine/engine.cpp");
        let slots = engine
            .split_once("*languages[] = {")
            .unwrap()
            .1
            .split_once("};")
            .unwrap()
            .0;
        let names = slots
            .split(',')
            .map(|s| s.trim().trim_matches('"'))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(std::collections::BTreeSet::from(LANGS).len(), 22);
        assert_eq!(names.as_slice(), LANGS.as_slice());
    }
    #[test]
    fn keep_soft_speaker_after_loud_one() {
        let input = [
            vec![0.5; RATE],
            vec![0.; RATE],
            vec![0.001; RATE],
            vec![0.; RATE],
            vec![0.3; RATE],
        ]
        .concat();
        assert_eq!(phrases(&input, true).len(), 3);
    }
    #[test]
    fn bounded_segments() {
        let s = vec![0.4; RATE * 46];
        let p = phrases(&s, true);
        assert!(p.iter().all(|x| x.len() <= 20 * RATE));
        assert_eq!(p.iter().map(|x| x.len()).sum::<usize>(), s.len());
    }
    #[test]
    fn a_short_pause_is_not_a_language_boundary() {
        let mut s = vec![0.05; RATE * 2];
        s[RATE..RATE + FRAME * 29].fill(0.);
        assert_eq!(phrases(&s, true).len(), 1);
        s[RATE..RATE + FRAME * 30].fill(0.);
        assert_eq!(phrases(&s, true).len(), 2);
    }
    #[test]
    fn unsupported_language_and_missing_wav() {
        assert!(decode(&mixed(), "xx", |_, _| panic!()).is_err());
        assert!(load(std::path::Path::new("/no/such/evoice-clip.wav")).is_err());
    }
    #[test]
    fn decoding_error_discards_partial_phrase() {
        let mut n = 0;
        let decoded = decode(&mixed(), "auto", |_, _| {
            n += 1;
            if n == 2 {
                Err("Failed".into())
            } else {
                Ok("first".into())
            }
        });
        assert_eq!(decoded, Err("Failed".into()));
    }
}
