//! Bounded PCM16 reader adapted from E-Voice Linux UI21 (linux/src/wav.rs).
//! Retain the Mac command-line limit of one hour. The microphone recording
//! limit is separate and is enforced in Audio.swift.
use std::{fs::File, io::Read, path::Path};

const MAX_BYTES: u64 = 256 * 1024 * 1024;

pub fn read_wav_mono(path: &Path) -> Result<(Vec<f32>, u32), String> {
    // Check non-regular paths before opening (a named pipe can block).
    if !path.is_file() {
        return Err("Expected a regular WAV file".into());
    }
    let f = File::open(path).map_err(|e| format!("Cannot open WAV: {e}"))?;
    let meta = f.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || !(44..=MAX_BYTES).contains(&meta.len()) {
        return Err("Invalid WAV size. Use a PCM16 file up to one hour.".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    f.take(meta.len() + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != meta.len() {
        return Err("WAV size changed while reading".into());
    }
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if bytes.len() < 44
        || bytes.len() as u64 > MAX_BYTES
        || &bytes[..4] != b"RIFF"
        || &bytes[8..12] != b"WAVE"
    {
        return Err("Expected a RIFF/WAVE file".into());
    }
    let u32_at = |p: usize| u32::from_le_bytes(bytes[p..p + 4].try_into().unwrap());
    let end = 8 + u32_at(4) as usize;
    if end < 44 || end > bytes.len() {
        return Err("Invalid RIFF length".into());
    }
    let mut format = None;
    let mut pcm = None;
    let mut pos = 12usize;
    while pos < end {
        if pos + 8 > end {
            return Err("Truncated WAV chunk header".into());
        }
        let n = u32_at(pos + 4) as usize;
        let next = pos + 8 + n;
        if next + n % 2 > end {
            return Err("Truncated WAV chunk".into());
        }
        let chunk = &bytes[pos + 8..next];
        match &bytes[pos..pos + 4] {
            b"fmt " if format.is_none() => format = Some(chunk),
            b"data" if pcm.is_none() => pcm = Some(chunk),
            b"fmt " | b"data" => return Err("Duplicate WAV chunks".into()),
            _ => (),
        }
        pos = next + n % 2;
    }
    let f = format.ok_or("Missing WAV format")?;
    let raw = pcm.ok_or("Missing WAV data")?;
    if f.len() < 16 {
        return Err("Missing PCM header".into());
    }
    let u16_at = |i| u16::from_le_bytes([f[i], f[i + 1]]);
    let channels = u16_at(2);
    let rate = u32::from_le_bytes(f[4..8].try_into().unwrap());
    if u16_at(0) != 1
        || u16_at(14) != 16
        || !(1..=2).contains(&channels)
        || u16_at(12) != channels * 2
    {
        return Err("Expected uncompressed PCM16 WAV, mono or stereo".into());
    }
    if rate as usize != crate::RATE {
        return Err(format!("Expected a 16 kHz WAV, received {rate} Hz"));
    }
    let stride = usize::from(channels) * 2;
    if u32::from_le_bytes(f[8..12].try_into().unwrap()) != rate * stride as u32 {
        return Err("Invalid PCM byte rate".into());
    }
    let count = raw.len() / stride;
    if raw.len() % stride != 0 || count == 0 || count > crate::MAX_SAMPLES {
        return Err("Expected complete frames of audio, up to one hour".into());
    }
    // Some recorders store one microphone and a completely empty channel.
    // Count active channels across the entire file. A zero crossing or a
    // temporary pause in either channel must not change the mix gain.
    let active = (0..stride)
        .step_by(2)
        .filter(|&offset| {
            raw.chunks_exact(stride)
                .any(|f| f[offset] != 0 || f[offset + 1] != 0)
        })
        .count()
        .max(1);
    let samples = raw
        .chunks_exact(stride)
        .map(|frame| {
            let sum: i32 = frame
                .chunks_exact(2)
                .map(|v| i16::from_le_bytes([v[0], v[1]]) as i32)
                .sum();
            sum as f32 / (active as f32 * 32768.0)
        })
        .collect();
    Ok((samples, rate))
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
        let data = [0i16, 16384, 16384, 0, -16384, 16384, 32767, 32767];
        let (samples, rate) = parse(&wav_bytes(2, 16000, &data)).unwrap();
        assert_eq!(rate, 16000);
        assert_eq!(samples, [0.25, 0.25, 0.0, 32767.0 / 32768.0]);
    }

    #[test]
    fn silent_stereo_channel_does_not_halve_microphone_gain() {
        let left = [113i16, 0, -97, 0, 0, 0, -32768, 0];
        let right = [0i16, 113, 0, -97, 0, 0, 0, -32768];
        for data in [left, right] {
            let (pcm, _) = parse(&wav_bytes(2, 16000, &data)).unwrap();
            assert_eq!(pcm, [113.0 / 32768.0, -97.0 / 32768.0, 0.0, -1.0]);
        }
        assert_eq!(parse(&wav_bytes(2, 16000, &[0; 8])).unwrap().0, [0.0; 4]);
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

    #[test]
    fn accept_padded_metadata_before_format() {
        let mut file = wav_bytes(1, 16000, &[1024; 100]);
        file.splice(12..12, *b"JUNK\x01\0\0\0a\0");
        let riff_size = (file.len() - 8) as u32;
        file[4..8].copy_from_slice(&riff_size.to_le_bytes());
        assert_eq!(parse(&file).unwrap().0.len(), 100);
    }

    #[test]
    fn reject_truncation_malformed_metadata_or_unsupported_format() {
        let mut file = wav_bytes(1, 16000, &[1024; 100]);
        for cut in 0..file.len() {
            assert!(parse(&file[..cut]).is_err());
        }
        file[20] = 3;
        assert!(parse(&file).is_err());
        file[20] = 1;
        file[28] ^= 1;
        assert!(parse(&file).is_err());
        file[28] ^= 1;
        file[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse(&file).is_err());
        assert!(parse(&wav_bytes(2, 16000, &[9])).is_err());
        assert!(parse(&wav_bytes(1, 44100, &[0])).is_err());
    }
}
