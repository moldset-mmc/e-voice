use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GHND};

use crate::text_insert::PasteProof;

const CF_UNICODETEXT: u32 = 13;

fn clipboard_text(text: &str) -> Vec<u16> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// Publishes a complete phrase as one clipboard change. The clipboard then owns the memory.
pub(crate) fn copy(owner: HWND, text: &str) -> Result<PasteProof, String> {
    if owner.0 == 0 || text.contains('\0') {
        return Err("Не удалось подготовить текст для буфера обмена.".into());
    }
    let wide = clipboard_text(text);
    let bytes = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        let allocation = GlobalAlloc(GHND, bytes)
            .map_err(|_| "Не удалось выделить память для буфера обмена.")?;
        let ptr = GlobalLock(allocation);
        if ptr.is_null() {
            let _ = GlobalFree(allocation);
            return Err("Не удалось подготовить данные для буфера обмена.".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), ptr.cast(), bytes);
        let _ = GlobalUnlock(allocation);

        // Clipboard managers may briefly own the clipboard after another app copies.
        let deadline = Instant::now() + Duration::from_millis(180);
        while OpenClipboard(owner).is_err() {
            if Instant::now() >= deadline {
                let _ = GlobalFree(allocation);
                return Err("Буфер обмена занят. Скопируйте фразу из «Последний текст».".into());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let saved = EmptyClipboard()
            .and_then(|_| SetClipboardData(CF_UNICODETEXT, HANDLE(allocation.0 as isize)));
        let closed = CloseClipboard();
        if saved.is_err() {
            let _ = GlobalFree(allocation);
            return Err("Не удалось записать фразу в буфер обмена.".into());
        }
        closed.map_err(|_| "Не удалось завершить запись в буфер обмена.")?;
        // Read the published version after closing the clipboard. Windows can
        // finalize additional formats while the clipboard is still open.
        let sequence = GetClipboardSequenceNumber();
        if sequence == 0 || GetClipboardOwner() != owner {
            return Err("Содержимое буфера обмена изменилось.".into());
        }
        Ok(PasteProof { owner, sequence })
    }
}

/// A format change does not invalidate a phrase that still belongs to us.
pub(crate) fn is_current(proof: PasteProof, text: &str) -> bool {
    unsafe {
        if GetClipboardOwner() != proof.owner {
            return false;
        }
        if GetClipboardSequenceNumber() == proof.sequence {
            return true;
        }
        let expected = clipboard_text(text);
        if OpenClipboard(proof.owner).is_err() {
            return false;
        }
        let matches = GetClipboardOwner() == proof.owner
            && GetClipboardData(CF_UNICODETEXT).is_ok_and(|handle| {
                let allocation = HGLOBAL(handle.0 as *mut _);
                let pointer = GlobalLock(allocation).cast::<u16>();
                if pointer.is_null() {
                    return false;
                }
                let units = GlobalSize(allocation) / std::mem::size_of::<u16>();
                let equal = units >= expected.len()
                    && std::slice::from_raw_parts(pointer, expected.len()) == expected;
                let _ = GlobalUnlock(allocation);
                equal
            });
        let sequence = GetClipboardSequenceNumber();
        let closed = CloseClipboard();
        matches
            && closed.is_ok()
            && sequence != 0
            && GetClipboardOwner() == proof.owner
            && GetClipboardSequenceNumber() == sequence
    }
}
