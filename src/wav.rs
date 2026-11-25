use std::path::Path;

/// Читает WAV PCM16 (1–2 канала, 8–192 кГц) и сводит к моно f32.
/// Возвращает (сэмплы, частота).
pub fn read_wav_mono(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let data = std::fs::read(path).map_err(|e| format!("не удалось прочитать WAV: {e}"))?;
    if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("не WAV-файл (ожидается RIFF/WAVE)".to_string());
    }
    let channels = u16::from_le_bytes([data[22], data[23]]);
    let rate = u32::from_le_bytes([data[24], data[25], data[26], data[27]]);
    let bits = u16::from_le_bytes([data[34], data[35]]);
    if bits != 16 {
        return Err(format!("поддерживается только PCM16, получено {bits} бит"));
    }
    if !(8000..=192000).contains(&rate) {
        return Err(format!("частота {rate} Гц вне диапазона 8000–192000"));
    }
    if !(1..=2).contains(&channels) {
        return Err(format!("поддерживаются 1–2 канала, получено {channels}"));
    }

    // Найти data-чанк (возможны другие чанки перед ним).
    let mut pos = 12usize;
    let mut samples: Option<&[u8]> = None;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        if id == b"data" {
            samples = Some(&data[pos + 8..(pos + 8 + size).min(data.len())]);
            break;
        }
        pos += 8 + size + (size & 1); // чанки выровнены по слову
    }
    let Some(bytes) = samples else {
        return Err("в WAV нет data-чанка".to_string());
    };

    let ch = channels as usize;
    let frames = bytes.len() / (ch * 2);
    let mut mono = Vec::with_capacity(frames);
    for frame in bytes.chunks_exact(ch * 2) {
        let mut sum = 0i64;
        for c in 0..ch {
            sum += i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]) as i64;
        }
        mono.push((sum / ch as i64) as i32 as f32 / 32768.0);
    }
    Ok((mono, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_bytes(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data_len).to_le_bytes());
        w.extend_from_slice(b"WAVE");
        w.extend_from_slice(b"fmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes()); // PCM
        w.extend_from_slice(&channels.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes()); // byte rate
        w.extend_from_slice(&(channels * 2).to_le_bytes()); // block align
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data_len.to_le_bytes());
        for s in samples {
            w.extend_from_slice(&s.to_le_bytes());
        }
        w
    }

    fn test_path(name: &str) -> std::path::PathBuf {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp");
        let _ = std::fs::create_dir_all(&dir);
        dir.join(format!("{}_{}", name, std::process::id()))
    }

    #[test]
    fn mono_wav_reads_samples() {
        let wav = wav_bytes(1, 16000, &[16384, -16384, 0]);
        let path = test_path("evoice_test_mono.wav");
        std::fs::write(&path, &wav).unwrap();
        let (samples, rate) = read_wav_mono(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(rate, 16000);
        assert_eq!(samples.len(), 3);
        assert!((samples[0] - 0.5).abs() < 1e-4);
        assert!((samples[1] + 0.5).abs() < 1e-4);
        assert_eq!(samples[2], 0.0);
    }

    #[test]
    fn stereo_downmixes_both_channels() {
        // Речь только справа: левый канал тихий, правый — тон.
        let interleaved = [0i16, 16384, 0, 16384, 0, 16384];
        let wav = wav_bytes(2, 16000, &interleaved);
        let path = test_path("evoice_test_stereo.wav");
        std::fs::write(&path, &wav).unwrap();
        let (samples, rate) = read_wav_mono(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(rate, 16000);
        assert_eq!(samples.len(), 3);
        // Среднее по каналам: (0 + 0.5) / 2 = 0.25.
        for s in samples {
            assert!((s - 0.25).abs() < 1e-4, "s={s}");
        }
    }

    #[test]
    fn pcm24_is_rejected() {
        // Заголовок с bits=24.
        let mut wav = wav_bytes(1, 16000, &[0]);
        wav[34] = 24;
        let path = test_path("evoice_test_pcm24.wav");
        std::fs::write(&path, &wav).unwrap();
        let result = read_wav_mono(&path);
        std::fs::remove_file(&path).ok();
        assert!(result.is_err());
    }

    #[test]
    fn non_wav_is_rejected() {
        let path = test_path("evoice_test_notwav.bin");
        std::fs::write(&path, b"not a wav at all").unwrap();
        let result = read_wav_mono(&path);
        std::fs::remove_file(&path).ok();
        assert!(result.is_err());
    }
}
