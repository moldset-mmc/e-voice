//! Per-user Linux settings. No transcripts or audio are written here.
use crate::{desktop::Shortcut, locales::LANGS};
use std::{
    env, fs, io,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::PathBuf,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    pub language: String,
    pub speech: String,
    pub shortcut: Shortcut,
    pub device: String,
    pub floating: bool,
    pub triple: bool,
    pub hide_after: bool,
    pub paste: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            speech: "auto".into(),
            device: String::new(),
            shortcut: Shortcut::default(),
            floating: true,
            triple: true,
            hide_after: true,
            paste: false,
        }
    }
}

fn root() -> Option<PathBuf> {
    let envdir = |k| {
        env::var_os(k)
            .map(PathBuf::from)
            .filter(|d| d.is_absolute())
    };
    Some(
        envdir("XDG_CONFIG_HOME")
            .or_else(|| envdir("HOME").map(|h| h.join(".config")))?
            .join("evoice-ui21"),
    )
}
fn valid_code(code: &str) -> bool {
    code == "auto" || LANGS.iter().any(|(key, _)| *key == code)
}
fn valid_device(value: &str) -> bool {
    value.len() <= 512 && !value.chars().any(char::is_control)
}
impl Preferences {
    fn parse(data: &str) -> Self {
        let mut cfg = Self::default();
        for (key, value) in data.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "language" if valid_code(value) => cfg.language = value.into(),
                "speech" if valid_code(value) => cfg.speech = value.into(),
                "shortcut" => {
                    cfg.shortcut = Shortcut::ALL
                        .into_iter()
                        .find(|k| k.label() == value)
                        .unwrap_or_default()
                }
                "device" if valid_device(value) => cfg.device = value.into(),
                "floating" => cfg.floating = value != "false",
                "triple" => cfg.triple = value != "false",
                "hide_after" => cfg.hide_after = value == "true",
                "paste" => cfg.paste = value == "true",
                _ => (),
            }
        }
        cfg
    }
    pub fn load() -> Self {
        root()
            .and_then(|dir| {
                let p = dir.join("settings.conf");
                let meta = fs::symlink_metadata(&p).ok()?;
                if !meta.is_file() || meta.len() > 8192 {
                    return None;
                }
                fs::read_to_string(p).ok()
            })
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }
    fn serialize(&self) -> String {
        format!(
            "language={}\nspeech={}\ndevice={}\nfloating={}\ntriple={}\nhide_after={}\npaste={}\nshortcut={}\n",
            self.language,
            self.speech,
            self.device,
            self.floating,
            self.triple,
            self.hide_after,
            self.paste, self.shortcut.label()
        )
    }
    pub fn save(&self) -> io::Result<()> {
        let dir = root().ok_or_else(|| io::Error::other("Missing configuration directory"))?;
        if !valid_code(&self.language) || !valid_code(&self.speech) || !valid_device(&self.device) {
            return Err(io::Error::other("Invalid preference"));
        }
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)?;
        if !fs::symlink_metadata(&dir)?.is_dir() {
            return Err(io::Error::other("Invalid configuration directory"));
        }
        let temp = dir.join(format!(".settings.{}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        let result = (|| {
            file.write_all(self.serialize().as_bytes())?;
            file.sync_all()?;
            fs::rename(&temp, dir.join("settings.conf"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_settings() {
        for (ui, _) in LANGS {
            let p = Preferences {
                language: ui.into(),
                speech: "ro".into(),
                device: "device.test".into(),
                ..Default::default()
            };
            assert_eq!(Preferences::parse(&p.serialize()), p);
        }
    }
    #[test]
    fn all_shortcuts_persist_and_old_config_keeps_default() {
        assert_eq!(
            Preferences::parse("language=ro\nhide_after=false\n").shortcut,
            Shortcut::CtrlAlt
        );
        assert_eq!(
            Preferences::parse("shortcut=Ctrl+V\n").shortcut,
            Shortcut::CtrlAlt
        );
        for shortcut in Shortcut::ALL {
            let p = Preferences {
                shortcut,
                ..Default::default()
            };
            assert_eq!(Preferences::parse(&p.serialize()), p);
        }
    }
    #[test]
    fn invalid_settings() {
        let p = Preferences::parse("language=xxxx\nspeech=xx\ndevice=bad\0\npaste=yes\n");
        assert_eq!(p, Preferences::default());
        assert!(!valid_device("device\npaste=true"));
    }
}
