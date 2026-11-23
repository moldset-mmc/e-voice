use std::env;
use std::path::PathBuf;

use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig, Wave};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: evoice <wav-file> <model-dir>");
        std::process::exit(2);
    }
    let wav_path = PathBuf::from(&args[1]);
    let model_dir = PathBuf::from(&args[2]);

    let wave = Wave::read(wav_path.to_str().expect("utf-8 path")).expect("read wav");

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

    let recognizer = OfflineRecognizer::create(&config).expect("create recognizer");
    let stream = recognizer.create_stream();
    stream.accept_waveform(wave.sample_rate(), wave.samples());
    recognizer.decode(&stream);
    let text = stream.get_result().map(|r| r.text).unwrap_or_default();
    println!("{text}");
}
