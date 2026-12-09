use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Shell::{FOLDERID_RoamingAppData, FOLDERID_Startup};

use crate::install;

pub(crate) const LOGON_ARG: &str = "--at-logon";

pub(crate) struct Registration {
    link: PathBuf,
    disabled: PathBuf,
}

impl Registration {
    pub(crate) fn current_user() -> Result<Self, String> {
        let startup = install::known_folder(&FOLDERID_Startup, "Автозагрузка")?;
        let preferences = install::known_folder(&FOLDERID_RoamingAppData, "данные пользователя")?;
        Ok(Self::in_folders(&startup, &preferences.join("EVoice")))
    }

    pub(crate) fn in_folders(startup: &Path, preferences: &Path) -> Self {
        Self {
            link: startup.join("EVoice.lnk"),
            // A single preference for all copies of E Voice used by this Windows account.
            disabled: preferences.join("autostart.disabled"),
        }
    }

    pub(crate) fn enabled(&self) -> Result<bool, String> {
        exists(&self.disabled).map(|off| !off)
    }

    pub(crate) fn active(&self) -> Result<bool, String> {
        Ok(self.enabled()?
            && exists(&self.link)?
            && install::shortcut_target(&self.link, LOGON_ARG)
                .ok()
                .flatten()
                .is_some_and(|exe| exe.is_file()))
    }

    pub(crate) fn sync(&self, exe: &Path, installing: bool) -> Result<(), String> {
        let _lock = RegistrationLock::acquire()?;
        if !self.enabled()? {
            return remove_if_present(&self.link);
        }
        if !installing && self.active()? {
            return Ok(());
        }
        self.write_link(exe)
    }

    pub(crate) fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let _lock = RegistrationLock::acquire()?;
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            self.enable(&exe)
        } else {
            self.disable()
        }
    }

    fn enable(&self, exe: &Path) -> Result<(), String> {
        self.write_link(exe)?;
        remove_if_present(&self.disabled)
    }

    fn disable(&self) -> Result<(), String> {
        let profile = self
            .disabled
            .parent()
            .expect("autostart preferences folder");
        fs::create_dir_all(profile).map_err(|e| e.to_string())?;
        // The logon entry checks this choice before opening windows, even if a
        // shortcut was already queued by Explorer or could not yet be deleted.
        fs::File::create(&self.disabled).map_err(|e| e.to_string())?;
        remove_if_present(&self.link)
    }

    fn write_link(&self, exe: &Path) -> Result<(), String> {
        let work = exe.parent().ok_or("Не найдена папка E Voice.")?;
        let startup = self.link.parent().expect("Startup folder");
        fs::create_dir_all(startup).map_err(|e| e.to_string())?;
        install::create_shortcut(exe, work, &self.link, Some(LOGON_ARG))
    }
}

struct RegistrationLock(HANDLE);

impl RegistrationLock {
    fn acquire() -> Result<Self, String> {
        unsafe {
            let handle = CreateMutexW(None, false, w!("Local\\EVoice.Rust.Autostart"))
                .map_err(|e| e.to_string())?;
            if matches!(
                WaitForSingleObject(handle, 3000),
                WAIT_OBJECT_0 | WAIT_ABANDONED
            ) {
                Ok(Self(handle))
            } else {
                let _ = CloseHandle(handle);
                Err("Настройка автозапуска занята. Повторите попытку.".into())
            }
        }
    }
}

impl Drop for RegistrationLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn exists(path: &Path) -> Result<bool, String> {
    path.try_exists().map_err(|e| e.to_string())
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn autostart_follows_the_installed_copy_and_remembers_user_choice() {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("autostart-{}-{id}", std::process::id()));
        let startup = root.join("Автозагрузка");
        let portable = root.join("Переносимая копия");
        let installed = root.join("Установленная копия");
        fs::create_dir_all(&portable).unwrap();
        fs::create_dir_all(&installed).unwrap();
        let portable = portable.join("evoice.exe");
        let installed_exe = installed.join("evoice.exe");
        fs::write(&portable, b"fixture").unwrap();
        fs::write(&installed_exe, b"fixture").unwrap();

        let registration = Registration::in_folders(&startup, &installed);
        let target = || {
            install::shortcut_target(&registration.link, LOGON_ARG)
                .unwrap()
                .unwrap()
        };
        assert!(registration.enabled().unwrap());
        registration.sync(&portable, false).unwrap();
        assert_eq!(target(), portable);
        assert!(registration.active().unwrap());
        registration.sync(&installed_exe, true).unwrap();
        assert_eq!(target(), installed_exe);
        registration.sync(&portable, false).unwrap();
        assert_eq!(target(), installed_exe);

        registration.set_enabled(false).unwrap();
        let resumed = Registration::in_folders(&startup, &installed);
        assert!(!resumed.enabled().unwrap());
        assert!(!resumed.active().unwrap());
        resumed.sync(&portable, false).unwrap();
        assert!(!resumed.link.exists());
        resumed.enable(&portable).unwrap();
        assert!(resumed.enabled().unwrap());
        assert_eq!(target(), portable);
        fs::remove_file(&portable).unwrap();
        resumed.sync(&installed_exe, false).unwrap();
        assert_eq!(target(), installed_exe);
        assert_eq!(fs::read_dir(&startup).unwrap().count(), 1);
        fs::remove_dir_all(&root).unwrap();
    }
}
