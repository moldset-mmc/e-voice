use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::core::BSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationValuePattern,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_ValuePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    IsWindowEnabled, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Порт text_key_events из windows_io.py: ввод UTF-16-юнитами, независимый от раскладки.
/// Возвращает тройки (wVk, wScan, dwFlags) для SendInput.
pub fn text_key_events(text: &str) -> Vec<(u16, u16, u32)> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut events = Vec::new();
    for ch in normalized.chars() {
        if ch == '\n' {
            events.push((0x0D, 0, 0));
            events.push((0x0D, 0, KEYEVENTF_KEYUP.0));
        } else {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf).iter().copied() {
                events.push((0, unit, KEYEVENTF_UNICODE.0));
                events.push((0, unit, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0));
            }
        }
    }
    events
}

// There is deliberately no SendInput fallback. A successful enqueue is not delivery.
const UNKNOWN: &str = "поле ввода не подтверждено";
const CHANGED: &str = "поле или позиция ввода изменились";
const UNVERIFIED: &str = "результат вставки не подтверждён; перед ручной вставкой проверьте поле";
const MAX_UNITS: usize = 16 * 1024;
type Check<T> = Result<T, String>;

fn require(ok: bool, reason: &str) -> Check<()> {
    if ok {
        Ok(())
    } else {
        Err(reason.into())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Focus {
    root: HWND,
    field: HWND,
    pid: u32,
    tid: u32,
}

fn focus() -> Check<Focus> {
    unsafe {
        let root = GetForegroundWindow();
        require(root.0 != 0, UNKNOWN)?;
        let mut pid = 0;
        let tid = GetWindowThreadProcessId(root, Some(&mut pid));
        require(tid != 0 && pid != 0 && pid != std::process::id(), UNKNOWN)?;
        let mut gui = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(tid, &mut gui).map_err(|_| UNKNOWN)?;
        let field = gui.hwndFocus;
        // GUI_CARETBLINKING alone is benign; menu, move/size and popup modes are not.
        require(
            gui.flags.0 & !1 == 0 && gui.hwndActive == root && field.0 != 0,
            UNKNOWN,
        )?;
        let mut field_pid = 0;
        require(
            GetWindowThreadProcessId(field, Some(&mut field_pid)) == tid
                && field_pid == pid
                && GetAncestor(field, GA_ROOT) == root
                && IsWindowVisible(field).as_bool()
                && IsWindowEnabled(field).as_bool()
                && GetForegroundWindow() == root,
            UNKNOWN,
        )?;
        Ok(Focus {
            root,
            field,
            pid,
            tid,
        })
    }
}

fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n as usize])
}

pub struct FieldTarget {
    focus: Focus,
    backend: Backend,
}
enum Backend {
    Edit(EditState),
    Browser(mpsc::Sender<Request>),
}
type Request = (String, Instant, mpsc::Sender<Check<()>>);

// A single HWND may front different application pages. Support direct children of
// simple classic windows only; a tab control, renderer or custom container anywhere
// in the tree makes the native path ineligible. This intentionally trades coverage
// for safety. The separate browser path must establish a live UIA document identity.
fn simple_native_host(f: Focus) -> bool {
    struct Tree {
        wanted: HWND,
        seen: bool,
        safe: bool,
        visits: usize,
    }
    unsafe extern "system" fn inspect(child: HWND, arg: LPARAM) -> BOOL {
        let tree = &mut *(arg.0 as *mut Tree);
        tree.seen |= child == tree.wanted;
        tree.visits += 1;
        tree.safe = tree.visits <= 64
            && matches!(
                class(child).to_ascii_lowercase().as_str(),
                "edit"
                    | "static"
                    | "button"
                    | "listbox"
                    | "combobox"
                    | "scrollbar"
                    | "msctls_statusbar32"
            );
        tree.safe.into()
    }
    if !matches!(
        class(f.root).to_ascii_lowercase().as_str(),
        "#32770" | "notepad" | "static"
    ) || unsafe { GetParent(f.field) } != f.root
    {
        return false;
    }
    let mut tree = Tree {
        wanted: f.field,
        seen: false,
        safe: true,
        visits: 0,
    };
    // EnumChildWindows' return value is unused per Win32; explicit state also
    // refuses an empty enumeration or one interrupted by an unknown child class.
    unsafe {
        let _ = EnumChildWindows(
            f.root,
            Some(inspect),
            LPARAM(&mut tree as *mut Tree as isize),
        );
    }
    tree.safe && tree.seen
}

pub fn capture_target() -> Check<FieldTarget> {
    let f = focus()?;
    let backend = if f.field != f.root && class(f.field).eq_ignore_ascii_case("Edit") {
        Backend::Edit(read_edit(f)?)
    } else if class(f.root).starts_with("Chrome_WidgetWin_")
        && (f.field == f.root || class(f.field) == "Chrome_RenderWidgetHostHWND")
    {
        Backend::Browser(capture_browser(f)?)
    } else {
        return Err(UNKNOWN.into());
    };
    require(focus()? == f, CHANGED)?;
    Ok(FieldTarget { focus: f, backend })
}

pub fn insert_text_into(target: &FieldTarget, text: &str) -> Check<()> {
    require(
        !text.is_empty()
            && !text.contains('\0')
            && text.encode_utf16().take(MAX_UNITS + 1).count() <= MAX_UNITS,
        UNKNOWN,
    )?;
    require(focus()? == target.focus, CHANGED)?;
    match &target.backend {
        Backend::Edit(initial) => deliver_edit(target.focus, initial, text),
        Backend::Browser(tx) => {
            let (done, result) = mpsc::channel();
            let budget = Duration::from_secs(3);
            tx.send((text.to_owned(), Instant::now() + budget, done))
                .map_err(|_| CHANGED)?;
            // Never retry: a provider may have accepted a write before a readback timeout.
            result.recv_timeout(budget).map_err(|_| UNVERIFIED)?
        }
    }
}

// Standard Edit messages below WM_USER: Windows marshals buffers across processes.
// Only external PIDs are permitted, including in tests. Do not replace with WM_SETTEXT
// (would destroy adjacent text) or with RichEdit/WM_USER messages (not marshalled).
const EM_GETSEL: u32 = 0xB0;
const EM_REPLACESEL: u32 = 0xC2;
const EM_GETPASSWORDCHAR: u32 = 0xD2;
const EM_GETLIMITTEXT: u32 = 0xD5;
fn message(h: HWND, msg: u32, w: usize, l: isize) -> Check<usize> {
    let mut result = 0;
    let ok = unsafe {
        SendMessageTimeoutW(
            h,
            msg,
            WPARAM(w),
            LPARAM(l),
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            180,
            Some(&mut result),
        )
    };
    require(ok.0 != 0, UNKNOWN)?;
    Ok(result)
}

#[derive(PartialEq, Eq)]
struct EditState {
    value: Vec<u16>,
    start: usize,
    end: usize,
    style: i32,
    limit: usize,
}

fn read_edit(f: Focus) -> Check<EditState> {
    require(
        focus()? == f && class(f.field).eq_ignore_ascii_case("Edit") && simple_native_host(f),
        CHANGED,
    )?;
    let h = f.field;
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) };
    require(
        style & WS_CHILD.0 as i32 != 0
            && style
                & (ES_PASSWORD
                    | ES_READONLY
                    | ES_NUMBER
                    | ES_LOWERCASE
                    | ES_UPPERCASE
                    | ES_OEMCONVERT)
                == 0,
        UNKNOWN,
    )?;
    require(message(h, EM_GETPASSWORDCHAR, 0, 0)? == 0, UNKNOWN)?;
    let n = message(h, WM_GETTEXTLENGTH, 0, 0)?;
    require(n <= MAX_UNITS, UNKNOWN)?;
    let mut value = vec![0xffffu16; n + 2];
    let len = message(h, WM_GETTEXT, value.len(), value.as_mut_ptr() as isize)?;
    require(len == n && value[n] == 0, UNKNOWN)?;
    value.truncate(n);
    let sel = message(h, EM_GETSEL, 0, 0)?;
    let start = sel & 0xffff;
    let end = (sel >> 16) & 0xffff;
    let limit = message(h, EM_GETLIMITTEXT, 0, 0)?;
    require(start <= end && end <= n && focus()? == f, CHANGED)?;
    Ok(EditState {
        value,
        start,
        end,
        style,
        limit,
    })
}

fn plan_edit(initial: &EditState, current: &EditState, text: &str) -> Check<(Vec<u16>, Vec<u16>)> {
    require(initial == current, CHANGED)?;
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    require(
        !normalized.contains('\n') || current.style & ES_MULTILINE != 0,
        UNKNOWN,
    )?;
    let mut inserted: Vec<u16> = normalized.replace('\n', "\r\n").encode_utf16().collect();
    let mut expected = current.value.clone();
    expected.splice(current.start..current.end, inserted.iter().copied());
    require(
        expected != current.value && expected.len() <= MAX_UNITS && expected.len() <= current.limit,
        UNKNOWN,
    )?;
    inserted.push(0);
    Ok((inserted, expected))
}

fn deliver_edit(f: Focus, initial: &EditState, text: &str) -> Check<()> {
    let (units, expected) = plan_edit(initial, &read_edit(f)?, text)?;
    require(focus()? == f, CHANGED)?;
    write_verified(
        || message(f.field, EM_REPLACESEL, 1, units.as_ptr() as isize).map(|_| ()),
        || Ok(read_edit(f)?.value == expected),
    )
}

// Once dispatched, an error does not mean "definitely not inserted". Do not retry.
fn write_verified(
    write: impl FnOnce() -> Check<()>,
    readback: impl FnOnce() -> Check<bool>,
) -> Check<()> {
    write().map_err(|_| UNVERIFIED)?;
    require(readback().map_err(|_| UNVERIFIED)?, UNVERIFIED)
}

// UIA interfaces stay on one dedicated MTA thread. In particular this holds the
// *original* live element and its ValuePattern, never a newly looked-up destination.
// Dropping the sender (cancel, empty transcript, shutdown) ends the worker without writing.
fn capture_browser(f: Focus) -> Check<mpsc::Sender<Request>> {
    let (ready, captured) = mpsc::channel();
    let (tx, rx) = mpsc::channel::<Request>();
    std::thread::Builder::new()
        .name("field-uia".into())
        .spawn(move || {
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
            if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .is_err()
            {
                return;
            }
            let _apartment = Apartment;
            let Ok(browser) = Browser::open(f) else {
                return;
            };
            if ready.send(()).is_ok() {
                if let Ok((text, deadline, done)) = rx.recv() {
                    let _ = done.send(browser.deliver(f, &text, deadline));
                }
            }
        })
        .map_err(|_| UNKNOWN)?;
    captured
        .recv_timeout(Duration::from_millis(1000))
        .map_err(|_| UNKNOWN)?;
    Ok(tx)
}

struct Browser {
    api: IUIAutomation2,
    field: IUIAutomationElement,
    document: IUIAutomationElement,
    value: IUIAutomationValuePattern,
}

impl Browser {
    fn open(f: Focus) -> Check<Self> {
        unsafe {
            let api: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| UNKNOWN)?;
            api.SetConnectionTimeout(300).map_err(|_| UNKNOWN)?;
            api.SetTransactionTimeout(300).map_err(|_| UNKNOWN)?;
            let (field, document) = Self::locate(&api, f)?;
            let value: IUIAutomationValuePattern = field
                .GetCurrentPatternAs(UIA_ValuePatternId)
                .map_err(|_| UNKNOWN)?;
            require(
                !value.CurrentIsReadOnly().map_err(|_| UNKNOWN)?.as_bool()
                    && value.CurrentValue().map_err(|_| UNKNOWN)?.is_empty(),
                UNKNOWN,
            )?;
            Ok(Self {
                api,
                field,
                document,
                value,
            })
        }
    }

    // A renderer HWND is shared by many DOM controls. Require an editable, focused
    // UIA element *inside a document under this foreground window*. The address bar,
    // background tabs, renderer itself, and unsupported providers are not text targets.
    fn locate(
        api: &IUIAutomation2,
        f: Focus,
    ) -> Check<(IUIAutomationElement, IUIAutomationElement)> {
        require(focus()? == f, CHANGED)?;
        unsafe {
            let root = api.ElementFromHandle(f.root).map_err(|_| UNKNOWN)?;
            let field = api.GetFocusedElement().map_err(|_| UNKNOWN)?;
            require(
                field.CurrentControlType().map_err(|_| UNKNOWN)? == UIA_EditControlTypeId
                    && field
                        .CurrentHasKeyboardFocus()
                        .map_err(|_| UNKNOWN)?
                        .as_bool()
                    && field.CurrentIsEnabled().map_err(|_| UNKNOWN)?.as_bool()
                    && !field.CurrentIsOffscreen().map_err(|_| UNKNOWN)?.as_bool()
                    && !field.CurrentIsPassword().map_err(|_| UNKNOWN)?.as_bool(),
                UNKNOWN,
            )?;
            let walker = api.ControlViewWalker().map_err(|_| UNKNOWN)?;
            let mut parent = field.clone();
            let mut document = None;
            for _ in 0..32 {
                parent = walker.GetParentElement(&parent).map_err(|_| UNKNOWN)?;
                if api
                    .CompareElements(&parent, &root)
                    .map_err(|_| UNKNOWN)?
                    .as_bool()
                {
                    require(focus()? == f, CHANGED)?;
                    return Ok((field, document.ok_or(UNKNOWN)?));
                }
                if document.is_none()
                    && parent.CurrentControlType().map_err(|_| UNKNOWN)?
                        == UIA_DocumentControlTypeId
                {
                    document = Some(parent.clone());
                }
            }
            Err(UNKNOWN.into())
        }
    }

    fn still_here(&self, f: Focus) -> Check<()> {
        let (field, doc) = Self::locate(&self.api, f)?;
        unsafe {
            require(
                self.api
                    .CompareElements(&field, &self.field)
                    .map_err(|_| CHANGED)?
                    .as_bool()
                    && self
                        .api
                        .CompareElements(&doc, &self.document)
                        .map_err(|_| CHANGED)?
                        .as_bool(),
                CHANGED,
            )
        }
    }

    fn deliver(&self, f: Focus, text: &str, deadline: Instant) -> Check<()> {
        // ValuePattern can replace a whole value, not insert at a caret. Never use it
        // on nonempty values, even with a selection. Multi-line handling is provider-specific.
        require(!text.contains(['\r', '\n']), UNKNOWN)?;
        self.still_here(f)?;
        unsafe {
            require(
                !self
                    .value
                    .CurrentIsReadOnly()
                    .map_err(|_| UNKNOWN)?
                    .as_bool()
                    && self.value.CurrentValue().map_err(|_| UNKNOWN)?.is_empty(),
                CHANGED,
            )?;
            let expected = BSTR::from(text);
            require(Instant::now() < deadline && focus()? == f, CHANGED)?;
            write_verified(
                || {
                    self.value
                        .SetValue(&expected)
                        .map_err(|_| UNVERIFIED.into())
                },
                || {
                    let after = self.value.CurrentValue().map_err(|_| UNVERIFIED)?;
                    self.still_here(f)?;
                    Ok(after == expected)
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(value: &str, start: usize, end: usize) -> EditState {
        EditState {
            value: value.encode_utf16().collect(),
            start,
            end,
            style: 0,
            limit: MAX_UNITS,
        }
    }

    #[test]
    fn accepted_but_unconfirmed_write_is_not_success_and_never_retried() {
        for observed in [Ok(false), Err("focus lost".into())] {
            let mut writes = 0;
            let result = write_verified(
                || {
                    writes += 1;
                    Ok(())
                },
                || observed,
            );
            assert_eq!(result, Err(UNVERIFIED.into()));
            assert_eq!(writes, 1);
        }
        assert_eq!(
            write_verified(|| Err("timeout".into()), || panic!("unexpected read")),
            Err(UNVERIFIED.into())
        );
        assert!(write_verified(|| Ok(()), || Ok(true)).is_ok());
    }

    #[test]
    fn native_plan_preserves_surroundings_and_uses_utf16_offsets() {
        let s = state("о😀кно", 1, 3);
        let (payload, expected) = plan_edit(&s, &s, "т").unwrap();
        assert_eq!(expected, "откно".encode_utf16().collect::<Vec<_>>());
        assert_eq!(payload, [0x0442, 0]);
    }
    #[test]
    fn no_write_when_value_selection_or_limit_changed() {
        let s = state("123", 1, 1);
        for changed in [
            state("123", 2, 2),
            state("124", 1, 1),
            EditState {
                limit: 2,
                ..state("123", 1, 1)
            },
        ] {
            assert!(plan_edit(&s, &changed, "x").is_err());
        }
        let small = EditState { limit: 3, ..s };
        assert!(plan_edit(&small, &small, "x").is_err());
    }
    #[test]
    fn no_success_on_unchanged_value_or_unsupported_newline() {
        let s = state("abc", 0, 1);
        assert!(plan_edit(&s, &s, "a").is_err());
        assert!(plan_edit(&s, &s, "\n").is_err());
        let multi = EditState {
            style: ES_MULTILINE,
            ..s
        };
        let (_, expected) = plan_edit(&multi, &multi, "Ж\n").unwrap();
        assert_eq!(expected, "Ж\r\nbc".encode_utf16().collect::<Vec<_>>());
    }

    #[test]
    fn latin_letter_encodes_unicode_input() {
        // 'A' = U+0041: keydown с UNICODE, keyup с UNICODE|KEYUP.
        assert_eq!(
            text_key_events("A"),
            vec![
                (0, 0x41, KEYEVENTF_UNICODE.0),
                (0, 0x41, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0),
            ]
        );
    }

    #[test]
    fn newline_sends_enter() {
        assert_eq!(
            text_key_events("\n"),
            vec![(0x0D, 0, 0), (0x0D, 0, KEYEVENTF_KEYUP.0),]
        );
    }

    #[test]
    fn crlf_normalizes_to_one_newline() {
        assert_eq!(text_key_events("\r\n"), text_key_events("\n"));
    }

    #[test]
    fn cyrillic_encodes_utf16_units() {
        // «П» = U+041F, «р» = U+0440.
        assert_eq!(
            text_key_events("Пр"),
            vec![
                (0, 0x041F, KEYEVENTF_UNICODE.0),
                (0, 0x041F, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0),
                (0, 0x0440, KEYEVENTF_UNICODE.0),
                (0, 0x0440, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0),
            ]
        );
    }

    #[test]
    fn surrogate_pair_encodes_both_halves() {
        // 😀 = U+1F600 → суррогатная пара D83D DE00.
        let events = text_key_events("😀");
        assert_eq!(events.len(), 4, "два юнита × (вниз+вверх)");
        assert_eq!(events[0], (0, 0xD83D, KEYEVENTF_UNICODE.0));
        assert_eq!(
            events[1],
            (0, 0xD83D, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0)
        );
        assert_eq!(events[2], (0, 0xDE00, KEYEVENTF_UNICODE.0));
        assert_eq!(
            events[3],
            (0, 0xDE00, KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0)
        );
    }
}
