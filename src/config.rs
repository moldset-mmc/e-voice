use std::path::Path;

use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig};

/// Проверяет полный комплект модели: encoder, decoder, joiner, tokens.
pub fn check_model_files(dir: &Path) -> Result<(), String> {
    let required = [
        "encoder.int8.onnx",
        "decoder.onnx",
        "joiner.onnx",
        "tokens.txt",
    ];
    let missing: Vec<&str> = required
        .iter()
        .filter(|n| !dir.join(n).is_file())
        .copied()
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Модель неполная: отсутствуют {}.",
            missing.join(", ")
        ))
    }
}

/// Собирает офлайн-распознаватель GigaAM (NeMo transducer) из каталога модели.
pub fn build_recognizer(model_dir: &Path) -> Result<OfflineRecognizer, String> {
    check_model_files(model_dir)?;

    let mut config = OfflineRecognizerConfig::default();
    config.model_config.transducer = OfflineTransducerModelConfig {
        encoder: Some(
            model_dir
                .join("encoder.int8.onnx")
                .to_string_lossy()
                .into_owned(),
        ),
        decoder: Some(
            model_dir
                .join("decoder.onnx")
                .to_string_lossy()
                .into_owned(),
        ),
        joiner: Some(model_dir.join("joiner.onnx").to_string_lossy().into_owned()),
    };
    config.model_config.tokens = Some(model_dir.join("tokens.txt").to_string_lossy().into_owned());
    config.model_config.model_type = Some("nemo_transducer".into());
    config.model_config.num_threads = 4;
    config.decoding_method = Some("greedy_search".into());

    OfflineRecognizer::create(&config).ok_or_else(|| {
        "Не удалось загрузить модель распознавания — файлы модели повреждены или неполны."
            .to_string()
    })
}
