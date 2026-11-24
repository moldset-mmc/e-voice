use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};

/// Печатает список доступных устройств ввода (диагностика, без захвата звука).
pub fn list_input_devices() {
    let host = cpal::default_host();
    match host.input_devices() {
        Ok(devices) => {
            let mut idx = 0;
            for device in devices {
                let name = device.name().unwrap_or_else(|_| "<без имени>".to_string());
                let cfg = match device.default_input_config() {
                    Ok(c) => format!(
                        "{} Гц, {} кан., {:?}",
                        c.sample_rate().0,
                        c.channels(),
                        c.sample_format()
                    ),
                    Err(_) => "нет конфигурации".to_string(),
                };
                println!("[{idx}] {name} — {cfg}");
                idx += 1;
            }
            if idx == 0 {
                println!("устройства ввода не найдены");
            }
        }
        Err(e) => eprintln!("не удалось перечислить устройства ввода: {e}"),
    }
}

/// Захват аудио с устройства ввода по умолчанию, сведённый к моно f32.
pub struct Recorder {
    pub rate: u32,
    stream: Option<Stream>,
    samples: Arc<Mutex<Vec<f32>>>,
    failed: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
}

impl Recorder {
    pub fn start() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| "нет устройства ввода (микрофона)".to_string())?;
        let config = device.default_input_config().map_err(|e| e.to_string())?;

        let sample_format = config.sample_format();
        let rate = config.sample_rate().0;
        let channels = config.channels();
        let stream_config: StreamConfig = config.into();

        let samples: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
        let failed = Arc::new(AtomicBool::new(false));
        let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let stream = build_stream(
            &device,
            &stream_config,
            sample_format,
            channels,
            Arc::clone(&samples),
            Arc::clone(&failed),
            Arc::clone(&error),
        )?;
        stream.play().map_err(|e| e.to_string())?;

        Ok(Recorder {
            rate,
            stream: Some(stream),
            samples,
            failed,
            error,
        })
    }

    /// Останавливает захват и возвращает накопленные моно f32-сэмплы.
    pub fn stop(&mut self) -> Vec<f32> {
        self.stream.take(); // дроп стрима останавливает и закрывает поток
        let mut guard = self.samples.lock().expect("samples lock");
        std::mem::take(&mut *guard)
    }

    /// Сбой потока (например, отключение микрофона во время записи).
    pub fn is_failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }

    /// Текст последней ошибки потока, если она была.
    pub fn take_error(&self) -> Option<String> {
        self.error.lock().expect("error").clone()
    }
}

fn build_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    format: SampleFormat,
    channels: u16,
    samples: Arc<Mutex<Vec<f32>>>,
    failed: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
) -> Result<Stream, String> {
    match format {
        SampleFormat::F32 => {
            build_stream_typed::<f32>(device, config, channels, samples, failed, error)
        }
        SampleFormat::I16 => {
            build_stream_typed::<i16>(device, config, channels, samples, failed, error)
        }
        SampleFormat::U16 => {
            build_stream_typed::<u16>(device, config, channels, samples, failed, error)
        }
        SampleFormat::I32 => {
            build_stream_typed::<i32>(device, config, channels, samples, failed, error)
        }
        SampleFormat::U32 => {
            build_stream_typed::<u32>(device, config, channels, samples, failed, error)
        }
        SampleFormat::I8 => {
            build_stream_typed::<i8>(device, config, channels, samples, failed, error)
        }
        SampleFormat::U8 => {
            build_stream_typed::<u8>(device, config, channels, samples, failed, error)
        }
        SampleFormat::F64 => {
            build_stream_typed::<f64>(device, config, channels, samples, failed, error)
        }
        other => Err(format!("неподдерживаемый формат сэмплов: {other:?}")),
    }
}

fn build_stream_typed<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: u16,
    samples: Arc<Mutex<Vec<f32>>>,
    failed: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
) -> Result<Stream, String>
where
    T: SizedSample + Sample,
    f32: FromSample<T>,
{
    let err_fn = move |e| {
        // Запоминаем ошибку и помечаем сбой — контроллер завершит запись.
        if let Ok(mut guard) = error.lock() {
            *guard = Some(format!("{e}"));
        }
        failed.store(true, Ordering::SeqCst);
    };
    let ch = channels as usize;
    device
        .build_input_stream(
            config,
            move |data: &[T], _info: &cpal::InputCallbackInfo| {
                if let Ok(mut guard) = samples.lock() {
                    if ch == 1 {
                        guard.extend(data.iter().map(|s| s.to_sample::<f32>()));
                    } else {
                        // Сведение интерливированных каналов к моно.
                        for frame in data.chunks(ch) {
                            let sum: f32 = frame.iter().map(|s| s.to_sample::<f32>()).sum();
                            guard.push(sum / ch as f32);
                        }
                    }
                }
            },
            err_fn,
            None,
        )
        .map_err(|e| e.to_string())
}
