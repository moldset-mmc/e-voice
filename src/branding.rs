use windows::core::PCWSTR;
use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, LoadIconW, LoadImageW, HICON, IMAGE_ICON, LR_SHARED, SM_CXSMICON, SM_CYSMICON,
};

const ICON_ID: i32 = 101;
pub const ICON_RESOURCE: PCWSTR = PCWSTR(ICON_ID as usize as *const u16);
pub const SHORTCUT_ICON_INDEX: i32 = -ICON_ID;

pub fn instance() -> windows::core::Result<HINSTANCE> {
    unsafe { GetModuleHandleW(None).map(|module| HINSTANCE(module.0)) }
}

pub fn window_icon(instance: HINSTANCE) -> HICON {
    unsafe { LoadIconW(instance, ICON_RESOURCE).unwrap_or_default() }
}

pub fn tray_icon() -> windows::core::Result<HICON> {
    let instance = instance()?;
    unsafe {
        LoadImageW(
            instance,
            ICON_RESOURCE,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        )
        .map(|icon| HICON(icon.0))
    }
}
