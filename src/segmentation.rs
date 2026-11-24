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
