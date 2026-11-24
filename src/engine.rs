use sherpa_onnx::OfflineRecognizer;

use crate::segmentation::segments;

/// Транскрибирует нормализованные f32-сэмплы моно, портируя _decode() из Python:
/// 200 мс нулевой подкладки с обеих сторон, пропуск тихих сегментов, жадный декод.
pub fn transcribe(recognizer: &OfflineRecognizer, samples: &[f32], rate: i32) -> String {
    let rate_usize = rate as usize;
    if samples.len() < rate_usize / 5 {
        return String::new();
    }
    let pad_len = rate_usize / 5;
    let mut texts: Vec<String> = Vec::new();

    for part in segments(samples, rate_usize, 20) {
        let peak = part.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        if peak < 0.001 {
            continue; // почти тихий сегмент
        }
        let mut waveform = Vec::with_capacity(pad_len * 2 + part.len());
        waveform.extend(std::iter::repeat(0.0f32).take(pad_len));
        waveform.extend_from_slice(part);
        waveform.extend(std::iter::repeat(0.0f32).take(pad_len));

        let stream = recognizer.create_stream();
        stream.accept_waveform(rate, &waveform);
        recognizer.decode(&stream);
        if let Some(result) = stream.get_result() {
            let text = result.text.trim().to_string();
            if !text.is_empty() {
                texts.push(text);
            }
        }
    }

    texts.join(" ")
}
