//! Offline recognition. The phrase detector mirrors the macOS implementation.
//! Boundaries are evaluated every 20 ms before requesting model inference.
#[path = "uzbek.rs"]
mod uzbek;
use crate::{segmentation, wav};

pub const RATE: usize = 16_000;
pub const MAX_SAMPLES: usize = RATE * 300;
const FRAME: usize = RATE / 50;
const PAUSE: usize = 30;
/// Stable model slot order. Automatic identification is slot zero.
pub const LANGS: [&str; 21] = [
    "ru", "en", "kk", "ky", "uz", "be", "fr", "es", "ba", "ka", "hy", "ro", "tk", "az", "tg", "de",
    "it", "nl", "pl", "pt", "tt",
];

pub(crate) fn load(path: &std::path::Path) -> Result<Vec<f32>, String> {
    let (audio, rate) = wav::read_wav_mono(path)?;
    if rate as usize != RATE || audio.is_empty() || audio.len() > MAX_SAMPLES {
        return Err("Use a non-empty 16 kHz PCM16 WAV (up to 5 minutes)".into());
    }
    Ok(audio)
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

pub(crate) fn decode(
    samples: &[f32],
    lang: &str,
    mut recognize: impl FnMut(&[f32], &str) -> Result<String, String>,
) -> Result<String, String> {
    if lang != "auto" && !LANGS.contains(&lang) {
        return Err("Unsupported language".into());
    }
    if samples.is_empty() || samples.len() > MAX_SAMPLES {
        return Err("Use 1 sample to 5 minutes of mono PCM at 16 kHz".into());
    }
    if !samples.iter().all(|s| s.is_finite() && s.abs() <= 1.) {
        return Err("Expected normalized PCM samples in [-1, 1]".into());
    }
    let mut text = String::new();
    for part in phrases(samples, lang == "auto") {
        // Even if a long recording is non-silent, a forced-language strip
        // inside it can be completely silent. Never decode these strips.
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
        for lang in &LANGS {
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

    #[test]
    fn model_codes_are_unique_and_match_the_native_slot_order() {
        let unique = std::collections::BTreeSet::from(LANGS);
        assert_eq!(unique.len(), 21);
        assert!(!unique.contains("auto"));
        let engine = include_str!("../engine/engine.cpp");
        let slot_table = engine
            .split_once("*languages[] = {")
            .unwrap()
            .1
            .split_once("};")
            .unwrap()
            .0;
        let names = slot_table
            .split(',')
            .map(|s| s.trim().trim_matches('"'))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(names[0], "auto");
        assert_eq!(&names[1..], LANGS.as_slice());
    }

    #[test]
    fn reject_bad_samples_without_inference() {
        for bad in [f32::NAN, f32::INFINITY, -1.1, 1.1] {
            assert!(decode(&[bad; FRAME], "es", |_, _| panic!()).is_err());
        }
        assert!(decode(&[], "en", |_, _| panic!()).is_err());
    }

    #[test]
    fn five_minutes_is_inclusive() {
        let full = vec![0.; MAX_SAMPLES + 1];
        assert_eq!(
            decode(&full[..MAX_SAMPLES], "auto", |_, _| panic!()).unwrap(),
            ""
        );
        assert!(decode(&full, "auto", |_, _| panic!()).is_err());
    }

    #[test]
    fn no_silent_inference_inside_long_manual_recordings() {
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
}
