use std::path::Path;

use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig};

/// Собирает офлайн-распознаватель GigaAM (NeMo transducer) из каталога модели.
pub fn build_recognizer(model_dir: &Path) -> OfflineRecognizer {
    let mut config = OfflineRecognizerConfig::default();
    config.model_config.transducer = OfflineTransducerModelConfig {
        encoder: Some(model_dir.join("encoder.int8.onnx").to_string_lossy().into_owned()),
        decoder: Some(model_dir.join("decoder.onnx").to_string_lossy().into_owned()),
        joiner: Some(model_dir.join("joiner.onnx").to_string_lossy().into_owned()),
    };
    config.model_config.tokens =
        Some(model_dir.join("tokens.txt").to_string_lossy().into_owned());
    config.model_config.model_type = Some("nemo_transducer".into());
    config.model_config.num_threads = 4;
    config.decoding_method = Some("greedy_search".into());

    OfflineRecognizer::create(&config)
        .expect("не удалось создать распознаватель (проверьте путь к модели)")
}
