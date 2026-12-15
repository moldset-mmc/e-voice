//! Rust front end for offline phrase recognition. The same WAV and 20s cut
//! implementation is compiled into both desktop platforms.
#[path = "../../../src/segmentation.rs"]
mod segmentation;
#[path = "../../../src/wav.rs"]
mod wav;

const RATE: usize = 16_000;
const FRAME: usize = RATE / 50;
const PAUSE: usize = 30; // 600 ms, evaluated in frames
const LANGS: [&str; 22] = [
    "auto", "ru", "en", "de", "es", "fr", "it", "nl", "pl", "pt", "ro", "az", "ba", "be", "hy",
    "ka", "ky", "kk", "tg", "tk", "tt", "uz",
];

fn load(path: &std::path::Path) -> Result<Vec<f32>, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || !(44..=256 * 1024 * 1024).contains(&meta.len()) {
        return Err("Invalid WAV file size".into());
    }
    let (audio, rate) = wav::read_wav_mono(path)?;
    if rate as usize != RATE || audio.is_empty() || audio.len() > RATE * 3600 {
        return Err("Use a non-empty 16 kHz PCM16 WAV (up to one hour)".into());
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

fn decode(
    samples: &[f32],
    lang: &str,
    mut recognize: impl FnMut(&[f32], &str) -> Result<String, String>,
) -> Result<String, String> {
    if !LANGS.contains(&lang) {
        return Err("Unsupported language".into());
    }
    let mut text = String::new();
    for part in phrases(samples, lang == "auto") {
        let phrase = recognize(part, lang)?;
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
