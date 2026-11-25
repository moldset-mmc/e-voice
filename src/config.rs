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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_root() -> std::path::PathBuf {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn check_model_files_reports_missing() {
        let dir = test_root().join(format!("model_missing_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("encoder.int8.onnx"), b"x").unwrap();
        let err = check_model_files(&dir).unwrap_err();
        assert!(err.contains("decoder.onnx"), "{err}");
        assert!(err.contains("joiner.onnx"), "{err}");
        assert!(err.contains("tokens.txt"), "{err}");
        assert!(!err.contains("encoder"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_model_files_ok_when_complete() {
        let dir = test_root().join(format!("model_full_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in [
            "encoder.int8.onnx",
            "decoder.onnx",
            "joiner.onnx",
            "tokens.txt",
        ] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        assert!(check_model_files(&dir).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
