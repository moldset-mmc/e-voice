use std::ffi::c_void;

use windows::core::{s, w};
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

const WCA_ACCENT_POLICY: i32 = 19;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: i32 = 4;
const ACCENT_FLAGS: i32 = 2;
/// Tint в формате AABBGGRR: альфа 0x85, светло-жемчужный (как в эталонном стекле).
const PEARL_TINT: u32 = 0x85_F3_EB_DF;

#[repr(C)]
struct AccentPolicy {
    state: i32,
    flags: i32,
    color: u32,
    animation: i32,
}

#[repr(C)]
struct WindowCompositionAttributeData {
    attribute: i32,
    data: *mut c_void,
    size: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *const WindowCompositionAttributeData) -> BOOL;

/// Применяет акриловое размытие (frosted glass) к окну через недокументированный
/// SetWindowCompositionAttribute. Возвращает false, если эффект недоступен —
/// тогда вызывающий код использует запасную полупрозрачность.
pub fn apply_acrylic(hwnd: HWND) -> bool {
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32")) else {
            return false;
        };
        let farproc = GetProcAddress(user32, s!("SetWindowCompositionAttribute"));
        let Some(fp) = farproc else {
            return false;
        };
        let func: SetWindowCompositionAttributeFn = std::mem::transmute(fp);

        let mut policy = AccentPolicy {
            state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            flags: ACCENT_FLAGS,
            color: PEARL_TINT,
            animation: 0,
        };
        let data = WindowCompositionAttributeData {
            attribute: WCA_ACCENT_POLICY,
            data: &mut policy as *mut AccentPolicy as *mut c_void,
            size: std::mem::size_of::<AccentPolicy>(),
        };
        func(hwnd, &data).as_bool()
    }
}
