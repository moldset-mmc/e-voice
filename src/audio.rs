use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputDevice {
    pub id: String,
    pub name: String,
}

fn input_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|description| {
            description
                .extended()
                .first()
                .map(String::as_str)
                .unwrap_or(description.name())
                .replace(['\r', '\n'], " ")
        })
        .unwrap_or_else(|_| "Микрофон без имени".into())
}

pub fn input_devices() -> Result<Vec<InputDevice>, String> {
    let host = cpal::default_host();
    let mut devices: Vec<_> = host
        .input_devices()
        .map_err(|error| error.to_string())?
        .filter_map(|device| {
            let id = device.id().ok()?;
            Some(InputDevice {
                id: id.to_string(),
                name: input_name(&device),
            })
        })
        .collect();
    devices.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    Ok(devices)
}

/// Печатает список доступных устройств ввода (диагностика, без захвата звука).
pub fn list_input_devices() {
    let host = cpal::default_host();
    match host.input_devices() {
        Ok(devices) => {
            let mut idx = 0;
            for device in devices {
                let name = input_name(&device);
                let cfg = match device.default_input_config() {
                    Ok(c) => format!(
                        "{} Гц, {} кан., {:?}",
                        c.sample_rate(),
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

/// Захват аудио с выбранного входа, сведённый к моно f32.
pub struct Recorder {
    pub rate: u32,
    stream: Option<Stream>,
    samples: Arc<Mutex<Vec<f32>>>,
    failed: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
}

impl Recorder {
    pub fn start(input: &InputDevice) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = if input.id.is_empty() {
            host.default_input_device()
                .ok_or_else(|| "Системный микрофон недоступен.".to_string())?
        } else {
            input
                .id
                .parse::<cpal::DeviceId>()
                .ok()
                .and_then(|id| host.device_by_id(&id))
                .filter(|device| device.supports_input())
                .ok_or_else(|| {
                    let name = if input.name.is_empty() {
                        "Выбранный микрофон"
                    } else {
                        &input.name
                    };
                    format!("{name} недоступен. Подключите его или выберите другой в настройках.")
                })?
        };
        let config = device.default_input_config().map_err(|e| e.to_string())?;

        let sample_format = config.sample_format();
        let rate = config.sample_rate();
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
        SampleFormat::I24 => {
            build_stream_typed::<cpal::I24>(device, config, channels, samples, failed, error)
        }
        SampleFormat::I32 => {
            build_stream_typed::<i32>(device, config, channels, samples, failed, error)
        }
        SampleFormat::U32 => {
            build_stream_typed::<u32>(device, config, channels, samples, failed, error)
        }
        SampleFormat::I64 => {
            build_stream_typed::<i64>(device, config, channels, samples, failed, error)
        }
        SampleFormat::U64 => {
            build_stream_typed::<u64>(device, config, channels, samples, failed, error)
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
                        for frame in data.chunks_exact(ch) {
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
