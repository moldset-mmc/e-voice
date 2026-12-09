use std::ffi::{c_void, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::core::{w, Interface, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, SHChangeNotify,
    SHGetKnownFolderPath, ShellLink, KF_FLAG_CREATE, SHCNE_CREATE, SHCNE_UPDATEITEM,
    SHCNF_FLUSHNOWAIT, SHCNF_PATHW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxIndirectW, MB_OK, MB_USERICON, MSGBOXPARAMSW,
};

use crate::autostart::Registration;

/// Устанавливает программу и создаёт ярлыки в системных папках текущего пользователя.
pub fn install(source_exe: &Path, model_dir: &Path) -> Result<(), String> {
    let target_dir = installed_folder()?;
    let desktop = known_folder(&FOLDERID_Desktop, "рабочий стол")?;
    let programs = known_folder(&FOLDERID_Programs, "меню «Пуск»")?;
    let startup = Registration::current_user()?;
    install_into(
        source_exe,
        model_dir,
        &target_dir,
        &desktop,
        &programs,
        &startup,
    )?;
    greet();
    Ok(())
}

pub(crate) fn installed_folder() -> Result<PathBuf, String> {
    Ok(known_folder(&FOLDERID_LocalAppData, "локальные данные")?.join("EVoice"))
}

fn install_into(
    source_exe: &Path,
    model_dir: &Path,
    target_dir: &Path,
    desktop: &Path,
    programs: &Path,
    startup: &Registration,
) -> Result<(), String> {
    // Проверяем ПОЛНЫЙ комплект модели до установки — без модели программа бесполезна.
    if let Err(e) = crate::config::check_model_files(model_dir) {
        return Err(format!("{e}\n\nКаталог: {}", model_dir.display()));
    }

    std::fs::create_dir_all(target_dir).map_err(|e| format!("не удалось создать каталог: {e}"))?;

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
    if let Some(parent) = source_exe
        .parent()
        .filter(|parent| !same_file(parent, target_dir))
    {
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

    for folder in [desktop, programs] {
        std::fs::create_dir_all(folder)
            .map_err(|error| format!("Не удалось открыть папку {}: {error}", folder.display()))?;
        let link = folder.join("EVoice.lnk");
        create_shortcut(&target_exe, target_dir, &link, None)
            .map_err(|error| format!("Не удалось сохранить ярлык {}: {error}", link.display()))?;
    }
    startup
        .sync(&target_exe, true)
        .map_err(|error| format!("E Voice установлен. Не удалось настроить автозапуск. {error}"))
}

struct ComApartment(bool);

impl ComApartment {
    fn enter() -> Result<Self, String> {
        let status = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if status == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        status.ok().map_err(|error| error.to_string())?;
        Ok(Self(true))
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Совпадают ли пути (защита от копирования exe в самого себя при повторной установке).
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

pub(crate) fn create_shortcut(
    target_exe: &Path,
    work_dir: &Path,
    lnk_path: &Path,
    argument: Option<&str>,
) -> Result<(), String> {
    let _com = ComApartment::enter()?;
    let exe = to_wide(target_exe);
    let work = to_wide(work_dir);
    let lnk = to_wide(lnk_path);
    let event = if lnk_path.exists() {
        SHCNE_UPDATEITEM
    } else {
        SHCNE_CREATE
    };
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        link.SetPath(PCWSTR(exe.as_ptr()))
            .map_err(|e| e.to_string())?;
        link.SetWorkingDirectory(PCWSTR(work.as_ptr()))
            .map_err(|e| e.to_string())?;
        if let Some(argument) = argument {
            link.SetArguments(&HSTRING::from(argument))
                .map_err(|e| e.to_string())?;
        }
        link.SetDescription(w!("EVoice — голосовой ввод"))
            .map_err(|e| e.to_string())?;
        link.SetIconLocation(PCWSTR(exe.as_ptr()), crate::branding::SHORTCUT_ICON_INDEX)
            .map_err(|e| e.to_string())?;
        let persist: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        persist
            .Save(PCWSTR(lnk.as_ptr()), true)
            .map_err(|e| e.to_string())?;
        SHChangeNotify(
            event,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            Some(lnk.as_ptr().cast()),
            None,
        );
    }
    Ok(())
}

pub(crate) fn shortcut_target(lnk_path: &Path, argument: &str) -> Result<Option<PathBuf>, String> {
    let _com = ComApartment::enter()?;
    let mut path = vec![0; 32768];
    let mut arguments = [0; 64];
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let persist: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        persist
            .Load(PCWSTR(to_wide(lnk_path).as_ptr()), STGM_READ)
            .map_err(|e| e.to_string())?;
        link.GetArguments(&mut arguments)
            .map_err(|e| e.to_string())?;
        if !arguments
            .iter()
            .copied()
            .take_while(|ch| *ch != 0)
            .eq(argument.encode_utf16())
        {
            return Ok(None);
        }
        link.GetPath(&mut path, std::ptr::null_mut(), 0)
            .map_err(|e| e.to_string())?;
    }
    let target = path.split(|ch| *ch == 0).next().unwrap_or_default();
    Ok((!target.is_empty()).then(|| PathBuf::from(OsString::from_wide(target))))
}

fn to_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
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

pub(crate) fn known_folder(id: &GUID, description: &str) -> Result<PathBuf, String> {
    let path = unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_CREATE, None)
            .map_err(|error| format!("Не найдена системная папка «{description}»: {error}"))?;
        let text = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast::<c_void>()));
        text.map_err(|error| error.to_string())?
    };
    if path.is_empty() {
        return Err(format!("Не найдена системная папка «{description}»."));
    }
    Ok(PathBuf::from(path))
}

fn greet() {
    if let Ok(instance) = crate::branding::instance() {
        let params = MSGBOXPARAMSW {
            cbSize: std::mem::size_of::<MSGBOXPARAMSW>() as u32,
            hInstance: instance,
            lpszText: w!("EVoice установлен.\n\nОткройте ярлык EVoice с микрофоном на рабочем столе или в меню «Пуск»."),
            lpszCaption: w!("EVoice"),
            dwStyle: MB_OK | MB_USERICON,
            lpszIcon: crate::branding::ICON_RESOURCE,
            ..Default::default()
        };
        unsafe { MessageBoxIndirectW(&params) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_file_detects_same_and_different_paths() {
        let leaf = format!("evoice_test_samefile_{}", std::process::id());
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(&leaf);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("evoice.exe");
        std::fs::write(&a, b"x").unwrap();
        // Тот же файл и через «..».
        assert!(same_file(&a, &a));
        assert!(same_file(
            &a,
            &dir.join("..").join(&leaf).join("evoice.exe")
        ));
        let b = dir.join("other.exe");
        std::fs::write(&b, b"y").unwrap();
        assert!(!same_file(&a, &b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_and_repair_both_shortcuts_with_the_application_icon() {
        use windows::Win32::System::Com::STGM_READ;

        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("evoice-shortcuts-{id}"));
        let package = temp.join("source");
        let model = package.join("models").join("gigaam-v3");
        let installed = temp.join("Installed");
        let desktop = temp.join("Redirected Desktop");
        let programs = temp.join("Programs");
        let startup_folder = temp.join("Startup");
        let startup = Registration::in_folders(&startup_folder, &installed);
        std::fs::create_dir_all(&model).unwrap();
        let exe = package.join("evoice.exe");
        std::fs::write(&exe, b"test program").unwrap();
        std::fs::write(package.join("LICENSE"), b"test license").unwrap();
        for name in [
            "encoder.int8.onnx",
            "decoder.onnx",
            "joiner.onnx",
            "tokens.txt",
        ] {
            std::fs::write(model.join(name), b"model fixture").unwrap();
        }
        install_into(&exe, &model, &installed, &desktop, &programs, &startup).unwrap();
        let installed_exe = installed.join("evoice.exe");
        let logon_link = startup_folder.join("EVoice.lnk");
        assert!(same_file(
            &shortcut_target(&logon_link, crate::autostart::LOGON_ARG)
                .unwrap()
                .unwrap(),
            &installed_exe
        ));
        startup.set_enabled(false).unwrap();
        let desktop_link = desktop.join("EVoice.lnk");
        std::fs::remove_file(&desktop_link).unwrap();
        install_into(
            &installed_exe,
            &installed.join("models").join("gigaam-v3"),
            &installed,
            &desktop,
            &programs,
            &startup,
        )
        .unwrap();
        assert!(!startup.enabled().unwrap());
        assert!(!logon_link.exists());

        {
            let _com = ComApartment::enter().unwrap();
            for link_path in [desktop_link, programs.join("EVoice.lnk")] {
                let mut path = [0u16; 1024];
                let mut icon_index = 0;
                unsafe {
                    let link: IShellLinkW =
                        CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                    let persist: IPersistFile = link.cast().unwrap();
                    persist
                        .Load(PCWSTR(to_wide(&link_path).as_ptr()), STGM_READ)
                        .unwrap();
                    link.GetIconLocation(&mut path, &mut icon_index).unwrap();
                }
                let end = path.iter().position(|value| *value == 0).unwrap();
                assert!(same_file(
                    Path::new(&String::from_utf16(&path[..end]).unwrap()),
                    &installed_exe
                ));
                assert_eq!(icon_index, crate::branding::SHORTCUT_ICON_INDEX);
            }
        }
        assert_eq!(
            std::fs::read(installed.join("LICENSE")).unwrap(),
            b"test license"
        );
        std::fs::remove_dir_all(&temp).unwrap();
    }
}
