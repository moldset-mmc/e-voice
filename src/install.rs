use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONINFORMATION, MB_OK, MESSAGEBOX_STYLE,
};

/// Устанавливает EVoice в %LOCALAPPDATA%\EVoice, создаёт ярлыки и показывает приветствие.
pub fn install(source_exe: &Path, model_dir: &Path) -> Result<(), String> {
    // Проверяем ПОЛНЫЙ комплект модели до установки — без модели программа бесполезна.
    if let Err(e) = crate::config::check_model_files(model_dir) {
        return Err(format!("{e}\n\nКаталог: {}", model_dir.display()));
    }

    let target_dir = local_appdata_dir().join("EVoice");
    std::fs::create_dir_all(&target_dir).map_err(|e| format!("не удалось создать каталог: {e}"))?;

    let target_exe = target_dir.join("evoice.exe");
    if !same_file(source_exe, &target_exe) {
        std::fs::copy(source_exe, &target_exe)
            .map_err(|e| format!("не удалось скопировать программу: {e}"))?;
    }

    // Модель и сопроводительные файлы (лицензии, THIRD_PARTY).
    let model_target = target_dir.join("models").join("gigaam-v3");
    if !same_file(model_dir, &model_target) {
        copy_dir(model_dir, &model_target)?;
    }
    if let Some(parent) = source_exe.parent() {
        for name in ["LICENSE", "THIRD_PARTY.txt"] {
            let src = parent.join(name);
            if src.is_file() {
                std::fs::copy(&src, target_dir.join(name))
                    .map_err(|e| format!("не удалось скопировать {name}: {e}"))?;
            }
        }
        let licenses = parent.join("licenses");
        if licenses.is_dir() {
            copy_dir(&licenses, &target_dir.join("licenses"))?;
        }
    }

    let shortcuts = [
        start_menu_dir().join("EVoice.lnk"),
        desktop_dir().join("EVoice.lnk"),
    ];
    for lnk in &shortcuts {
        create_shortcut(&target_exe, &target_dir, lnk)?;
    }

    greet();
    Ok(())
}

/// Совпадают ли пути (защита от копирования exe в самого себя при повторной установке).
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

fn create_shortcut(target_exe: &Path, work_dir: &Path, lnk_path: &Path) -> Result<(), String> {
    let exe = to_wide(target_exe);
    let work = to_wide(work_dir);
    let lnk = to_wide(lnk_path);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        link.SetPath(PCWSTR(exe.as_ptr()))
            .map_err(|e| e.to_string())?;
        link.SetWorkingDirectory(PCWSTR(work.as_ptr()))
            .map_err(|e| e.to_string())?;
        link.SetDescription(w!("EVoice — голосовой ввод"))
            .map_err(|e| e.to_string())?;
        link.SetIconLocation(PCWSTR(exe.as_ptr()), 0)
            .map_err(|e| e.to_string())?;
        let persist: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        persist
            .Save(PCWSTR(lnk.as_ptr()), true)
            .map_err(|e| e.to_string())?;
        CoUninitialize();
    }
    Ok(())
}

fn to_wide(path: &Path) -> Vec<u16> {
    path.to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn local_appdata_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn start_menu_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|p| {
            p.join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

fn desktop_dir() -> PathBuf {
    // Настоящий рабочий стол через Known Folder API (учитывает перенаправление OneDrive и т.п.).
    unsafe {
        if let Ok(path) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) {
            let s = path.to_string().unwrap_or_default();
            CoTaskMemFree(Some(path.0 as *const c_void));
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|p| p.join("Desktop"))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn greet() {
    unsafe {
        let _ = MessageBoxW(
            None,
            w!("EVoice установлен!\n\nЯрлыки созданы в меню «Пуск» и на рабочем столе.\nДобро пожаловать!"),
            w!("EVoice"),
            MESSAGEBOX_STYLE(MB_OK.0 | MB_ICONINFORMATION.0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_file_detects_same_and_different_paths() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!("evoice_test_samefile_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("evoice.exe");
        std::fs::write(&a, b"x").unwrap();
        // Тот же файл и через «..».
        assert!(same_file(&a, &a));
        assert!(same_file(
            &a,
            &dir.join("..")
                .join(format!("evoice_test_samefile_{}", std::process::id()))
                .join("evoice.exe")
        ));
        let b = dir.join("other.exe");
        std::fs::write(&b, b"y").unwrap();
        assert!(!same_file(&a, &b));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
