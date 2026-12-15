//! Both desktop and command-line dictation go through the same Rust pipeline.
mod bridge;
mod core;
#[cfg(feature = "desktop")]
mod desktop;
#[cfg(feature = "desktop")]
mod locales;
mod segmentation;
#[cfg(feature = "desktop")]
mod ui;
mod wav;

use std::ffi::OsString;
use std::path::Path;

pub use crate::core::{LANGS, MAX_SAMPLES, RATE};

/// Mono PCM at 16 kHz, normalized to [-1, 1]. Empty output means no speech.
pub fn transcribe(pcm: &[f32], language: &str) -> Result<String, String> {
    core::decode(pcm, language, bridge::recognize)
}

pub fn transcribe_file(path: &Path, language: &str) -> Result<String, String> {
    let pcm = core::load(path)?;
    transcribe(&pcm, language)
}

const HELP: &str = "E-Voice 2.0.0 · Linux
  evoice                             Open the desktop app
  evoice --transcribe FILE [LANG]    PCM16 WAV, 16 kHz, mono/stereo, up to 5 min
  evoice --languages                 List supported language codes
  evoice --version                   Print version
  evoice --ui-smoke                  Test the desktop interface
LANG defaults to auto. Output is UTF-8. Exit codes: 0 success, 1 error,
2 invalid command, 3 no speech.";

fn execute(args: &[OsString]) -> i32 {
    match args {
        #[cfg(feature = "desktop")]
        [] => ui::run(),
        #[cfg(feature = "desktop")]
        [flag] if flag == "--ui-smoke" => ui::smoke(),
        [flag] if flag == "--version" || flag == "-V" => {
            println!("E-Voice {}", env!("CARGO_PKG_VERSION"));
            0
        }
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{HELP}");
            0
        }
        [flag] if flag == "--languages" => {
            println!("{}", LANGS.join("\n"));
            0
        }
        [cmd, file] | [cmd, file, _] if cmd == "--transcribe" || cmd == "transcribe" => {
            let lang = match args.get(2) {
                None => "auto",
                Some(s) => s.to_str().unwrap_or(""),
            };
            if lang != "auto" && !LANGS.contains(&lang) {
                eprintln!("Unsupported language. See evoice --languages.");
                return 2;
            }
            match transcribe_file(Path::new(file), lang) {
                Ok(s) if s.is_empty() => 3,
                Ok(s) => {
                    println!("{s}");
                    0
                }
                Err(error) => {
                    eprintln!("E-Voice: {error}");
                    1
                }
            }
        }
        _ => {
            eprintln!("{HELP}");
            2
        }
    }
}

fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    std::process::exit(execute(&args));
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn reject_missing_or_invalid_args() {
        assert_eq!(execute(&["transcribe".into()]), 2);
        assert_eq!(
            execute(&["transcribe".into(), "input".into(), "xx".into()]),
            2
        );
        assert_eq!(
            execute(&[
                "--transcribe".into(),
                "input".into(),
                "en".into(),
                "extra".into()
            ]),
            2
        );
    }

    #[test]
    fn help_version_and_languages() {
        for opt in ["--version", "--help", "--languages"] {
            assert_eq!(execute(&[opt.into()]), 0);
        }
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn desktop_and_model_expose_identical_language_sets() {
        use std::collections::BTreeSet;
        let ui = crate::locales::LANGS.map(|(code, _name)| code);
        assert_eq!(BTreeSet::from(ui), BTreeSet::from(LANGS));
    }

    #[test]
    fn silent_input_never_needs_the_model() {
        for lang in LANGS.into_iter().chain(["auto"]) {
            assert_eq!(transcribe(&[0.; RATE], lang).unwrap(), "");
        }
    }
}
