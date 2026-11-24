/// Точный порт segment_end из speech_engine.py: выбирает тихий разрез 200 мс
/// в последних пяти секундах, чтобы не резать речь на границе 20-секундного окна.
fn segment_end(samples: &[f32], cursor: usize, rate: usize, limit: usize) -> usize {
    let end = (cursor + limit).min(samples.len());
    if end < samples.len() {
        let window = (rate / 5).max(1);
        let start = (cursor + rate).max(end.saturating_sub(5 * rate));
        let stop = end - window + 1;
        let mut best = start;
        let mut best_energy = f32::INFINITY;
        let mut i = start;
        while i < stop {
            let energy: f32 = samples[i..i + window].iter().map(|v| v * v).sum();
            if energy < best_energy {
                best_energy = energy;
                best = i;
            }
            i += window;
        }
        best + window / 2
    } else {
        end
    }
}

/// Режет сэмплы на сегменты до `seconds` секунд, портируя segments() из Python.
pub fn segments(samples: &[f32], rate: usize, seconds: usize) -> Vec<&[f32]> {
    let limit = rate * seconds;
    let mut out = Vec::new();
    let mut cursor = 0;
    while cursor < samples.len() {
        let end = segment_end(samples, cursor, rate, limit);
        out.push(&samples[cursor..end]);
        cursor = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Прямоугольный тон: все сэмплы одинаковые (не тихие).
    fn tone(len: usize) -> Vec<f32> {
        vec![0.5f32; len]
    }

    /// Буфер с тихим участком [quiet_start, quiet_start + quiet_len).
    fn tone_with_gap(len: usize, quiet_start: usize, quiet_len: usize) -> Vec<f32> {
        let mut v = vec![0.5f32; len];
        for s in &mut v[quiet_start..(quiet_start + quiet_len).min(len)] {
            *s = 0.0;
        }
        v
    }

    #[test]
    fn segment_end_short_buffer_returns_len() {
        let samples = tone(1000);
        // limit больше длины — разрез в конце.
        assert_eq!(segment_end(&samples, 0, 16000, 20 * 16000), 1000);
    }

    #[test]
    fn segment_end_cuts_at_quiet_window() {
        let rate = 16000usize;
        let limit = 20 * rate;
        let len = limit + 10 * rate; // 30 с
        let quiet_start = limit - 3 * rate; // тихий участок в последних 5 секундах сегмента
        let samples = tone_with_gap(len, quiet_start, 1000);
        let end = segment_end(&samples, 0, rate, limit);
        let window = rate / 5;
        // Разрез должен попасть в тихий участок (в пределах одного окна).
        assert!(
            (end as i64 - (quiet_start + window / 2) as i64).abs() <= window as i64,
            "разрез должен быть рядом с тихим участком, end={end}, quiet={quiet_start}"
        );
    }

    #[test]
    fn segments_splits_long_buffer() {
        let rate = 16000usize;
        let len = 45 * rate; // 45 с → минимум 3 сегмента по 20 с
        let samples = tone(len);
        let parts = segments(&samples, rate, 20);
        assert!(
            parts.len() >= 3,
            "ожидалось >=3 сегмента, получено {}",
            parts.len()
        );
        // Сумма длин сегментов = длина буфера (без пропусков).
        let total: usize = parts.iter().map(|p| p.len()).sum();
        assert_eq!(total, len);
    }

    #[test]
    fn segments_empty_buffer() {
        let parts = segments(&[], 16000, 20);
        assert!(parts.is_empty());
    }
}
