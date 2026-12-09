use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::core::BSTR;
use windows::Win32::Foundation::{BOOL, E_NOINTERFACE, E_POINTER, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationTextRange, IUIAutomationValuePattern, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_TextPatternId, UIA_ValuePatternId, UIA_E_NOTSUPPORTED,
    UIA_E_TIMEOUT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, IsWindowEnabled, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_CONTROL, VK_LWIN,
    VK_MENU, VK_RWIN, VK_SHIFT, VK_V,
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

// Explicit clipboard paste is allowed only for the editable field verified at stop.
const UNKNOWN: &str = "поле ввода не подтверждено";
const CHANGED: &str = "поле или позиция ввода изменились";
const UNVERIFIED: &str = "результат вставки не подтверждён; перед ручной вставкой проверьте поле";
const MAX_UNITS: usize = 16 * 1024;
const EDIT_VERIFY_TIME: Duration = Duration::from_millis(700);
const UIA_VERIFY_TIME: Duration = Duration::from_millis(1200);
const UIA_CAPTURE_TIME: Duration = Duration::from_secs(7);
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
#[derive(Clone, Copy)]
pub(crate) struct PasteProof {
    pub owner: HWND,
    pub sequence: u32,
}
struct Request {
    text: String,
    clipboard: Option<PasteProof>,
    deadline: Instant,
    done: mpsc::Sender<Check<()>>,
}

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
    capture(focus()?, false)?.ok_or_else(|| UNKNOWN.into())
}

pub(crate) struct PendingTarget(mpsc::Receiver<FieldTarget>);

impl PendingTarget {
    pub(crate) fn resolve(self) -> Option<FieldTarget> {
        self.0.recv_timeout(UIA_CAPTURE_TIME).ok()
    }
}

pub(crate) fn begin_dictation_target() -> Option<PendingTarget> {
    begin_capture(focus().ok()?)
}

// Keep the Chromium accessibility provider active while the microphone records.
// The stop shortcut takes its own snapshot of the current field and caret.
pub(crate) fn warm_browser() -> Option<PendingTarget> {
    let f = focus().ok()?;
    if class(f.root).starts_with("Chrome_WidgetWin_") {
        begin_capture(f)
    } else {
        None
    }
}

fn begin_capture(f: Focus) -> Option<PendingTarget> {
    let (ready, target) = mpsc::channel();
    // A slow UI Automation provider must not delay stopping the microphone.
    std::thread::Builder::new()
        .name("capture-field".into())
        .spawn(move || {
            let settled = if class(f.root).starts_with("Chrome_WidgetWin_") {
                wait_for_keys(f, Instant::now() + Duration::from_millis(1500))
            } else {
                Ok(())
            };
            if let Ok(Some(field)) = settled.and_then(|()| capture(f, true)) {
                let _ = ready.send(field);
            }
        })
        .ok()?;
    Some(PendingTarget(target))
}

pub(crate) fn no_active_field() -> bool {
    let root = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(root, Some(&mut pid)) };
    if root.0 == 0 || pid == std::process::id() {
        return true;
    }
    match focus() {
        Ok(f) => matches!(capture(f, true), Ok(None)),
        Err(_) => matches!(
            class(root).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd"
        ),
    }
}

fn capture(f: Focus, for_dictation: bool) -> Check<Option<FieldTarget>> {
    require(focus()? == f, CHANGED)?;
    let native_edit = f.field != f.root && class(f.field).eq_ignore_ascii_case("Edit");
    let chromium = class(f.root).starts_with("Chrome_WidgetWin_");
    let browser_window =
        chromium && (f.field == f.root || class(f.field) == "Chrome_RenderWidgetHostHWND");
    let backend = if native_edit && (!for_dictation || simple_native_host(f)) {
        let style = unsafe { GetWindowLongW(f.field, GWL_STYLE) };
        if style & (ES_PASSWORD | ES_READONLY) != 0 {
            return Ok(None);
        }
        Backend::Edit(read_edit(f)?)
    } else if browser_window || for_dictation {
        let Some(sender) = capture_browser(f, for_dictation, chromium)? else {
            return Ok(None);
        };
        Backend::Browser(sender)
    } else {
        return Ok(None);
    };
    require(focus()? == f, CHANGED)?;
    Ok(Some(FieldTarget { focus: f, backend }))
}

pub fn insert_text_into(target: &FieldTarget, text: &str) -> Check<()> {
    insert(target, text, None, false)
}

pub(crate) fn insert_dictation(
    target: &FieldTarget,
    text: &str,
    clipboard: Option<PasteProof>,
) -> Check<()> {
    insert(target, text, clipboard, true)
}

fn insert(
    target: &FieldTarget,
    text: &str,
    clipboard: Option<PasteProof>,
    for_dictation: bool,
) -> Check<()> {
    require(
        !text.is_empty()
            && !text.as_bytes().contains(&0)
            && text.encode_utf16().take(MAX_UNITS + 1).count() <= MAX_UNITS,
        UNKNOWN,
    )?;
    require(focus()? == target.focus, CHANGED)?;
    match &target.backend {
        Backend::Edit(initial) => deliver_edit(target.focus, initial, text, for_dictation),
        Backend::Browser(tx) => {
            let (done, result) = mpsc::channel();
            let budget = Duration::from_secs(3);
            tx.send(Request {
                text: text.to_owned(),
                clipboard,
                deadline: Instant::now() + budget,
                done,
            })
            .map_err(|_| CHANGED)?;
            // A timeout after dispatch is ambiguous. Never paste a second time.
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

fn deliver_edit(f: Focus, initial: &EditState, text: &str, for_dictation: bool) -> Check<()> {
    let (units, expected) = plan_edit(initial, &read_edit(f)?, text)?;
    require(focus()? == f, CHANGED)?;
    let write = || message(f.field, EM_REPLACESEL, 1, units.as_ptr() as isize).map(|_| ());
    if for_dictation {
        // A busy control can apply the message before it returns to the caller.
        let _ = write();
        return confirm_input(f, Instant::now() + EDIT_VERIFY_TIME, || {
            Ok(read_edit(f).is_ok_and(|current| current.value == expected))
        });
    }
    write_verified(write, || Ok(read_edit(f)?.value == expected))
}

fn confirm_input(
    target: Focus,
    deadline: Instant,
    readback: impl Fn() -> Check<bool>,
) -> Check<()> {
    while Instant::now() < deadline && focus().ok() == Some(target) {
        if readback()? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(18));
    }
    Err(UNVERIFIED.into())
}

fn wait_for_keys(target: Focus, deadline: Instant) -> Check<()> {
    while [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_V]
        .iter()
        .any(|key| unsafe { GetAsyncKeyState(key.0 as i32) < 0 })
    {
        require(Instant::now() < deadline && focus()? == target, CHANGED)?;
        std::thread::sleep(Duration::from_millis(12));
    }
    require(focus()? == target, CHANGED)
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
fn capture_browser(
    f: Focus,
    for_dictation: bool,
    chromium: bool,
) -> Check<Option<mpsc::Sender<Request>>> {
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
            let result = Browser::open(f, for_dictation, chromium);
            let found = result.as_ref().map(Option::is_some).map_err(Clone::clone);
            if ready.send(found).is_err() {
                return;
            }
            let Ok(Some(browser)) = result else {
                return;
            };
            if let Ok(request) = rx.recv() {
                let status = if browser.paste_value.is_some() {
                    browser.paste(f, &request)
                } else {
                    browser.deliver(f, &request.text, request.deadline)
                };
                let _ = request.done.send(status);
            }
        })
        .map_err(|_| UNKNOWN)?;
    let found = captured
        .recv_timeout(UIA_CAPTURE_TIME)
        .map_err(|_| UNKNOWN)??;
    Ok(found.then_some(tx))
}

struct Browser {
    api: IUIAutomation2,
    field: IUIAutomationElement,
    document: Option<IUIAutomationElement>,
    value: IUIAutomationValuePattern,
    paste_value: Option<BSTR>,
    selection: Option<IUIAutomationTextRange>,
    chromium: bool,
}

impl Browser {
    fn open(f: Focus, for_dictation: bool, chromium: bool) -> Check<Option<Self>> {
        unsafe {
            let api: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| UNKNOWN)?;
            api.SetConnectionTimeout(1000).map_err(|_| UNKNOWN)?;
            api.SetTransactionTimeout(1100).map_err(|_| UNKNOWN)?;
            let retry_until = Instant::now() + Duration::from_secs(4);
            loop {
                let result = Self::open_focused(&api, f, for_dictation, chromium);
                if matches!(result, Ok(Some(_)))
                    || !chromium
                    || !for_dictation
                    || Instant::now() >= retry_until
                    || focus().ok() != Some(f)
                {
                    return result;
                }
                // Chromium can populate the accessibility tree after the first query.
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }

    fn open_focused(
        api: &IUIAutomation2,
        f: Focus,
        for_dictation: bool,
        chromium: bool,
    ) -> Check<Option<Self>> {
        unsafe {
            let Some((field, document)) = Self::locate(api, f, chromium, for_dictation)? else {
                return Ok(None);
            };
            let value: IUIAutomationValuePattern =
                match field.GetCurrentPatternAs(UIA_ValuePatternId) {
                    Ok(value) => value,
                    Err(error)
                        if (matches!(error.code(), E_NOINTERFACE | E_POINTER)
                            || error.code().0 as u32 == UIA_E_NOTSUPPORTED)
                            && field.CurrentControlType().map_err(|_| UNKNOWN)?
                                == UIA_DocumentControlTypeId =>
                    {
                        return Ok(None);
                    }
                    Err(_) => return Err(UNKNOWN.into()),
                };
            if value.CurrentIsReadOnly().map_err(|_| UNKNOWN)?.as_bool() {
                return Ok(None);
            }
            let initial = value.CurrentValue().map_err(|_| UNKNOWN)?;
            require(
                initial.len() <= MAX_UNITS && (for_dictation || initial.is_empty()),
                UNKNOWN,
            )?;
            let selection = if for_dictation && !initial.is_empty() {
                Some(Self::selection(&field)?)
            } else {
                None
            };
            Ok(Some(Self {
                api: api.clone(),
                field,
                document,
                value,
                paste_value: for_dictation.then_some(initial),
                selection,
                chromium,
            }))
        }
    }

    // A renderer HWND is shared by many DOM controls. Require an editable, focused
    // UIA element *inside a document under this foreground window*. The address bar,
    // background tabs, renderer itself, and unsupported providers are not text targets.
    fn locate(
        api: &IUIAutomation2,
        f: Focus,
        chromium: bool,
        for_dictation: bool,
    ) -> Check<Option<(IUIAutomationElement, Option<IUIAutomationElement>)>> {
        require(focus()? == f, CHANGED)?;
        unsafe {
            let root = api.ElementFromHandle(f.root).map_err(|_| UNKNOWN)?;
            let field = api.GetFocusedElement().map_err(|_| UNKNOWN)?;
            let field_type = field.CurrentControlType().map_err(|_| UNKNOWN)?;
            if (field_type != UIA_EditControlTypeId
                && !(for_dictation && field_type == UIA_DocumentControlTypeId))
                || !field.CurrentIsEnabled().map_err(|_| UNKNOWN)?.as_bool()
                || field.CurrentIsOffscreen().map_err(|_| UNKNOWN)?.as_bool()
                || field.CurrentIsPassword().map_err(|_| UNKNOWN)?.as_bool()
            {
                require(focus()? == f, CHANGED)?;
                return Ok(None);
            }
            require(
                field
                    .CurrentHasKeyboardFocus()
                    .map_err(|_| UNKNOWN)?
                    .as_bool(),
                UNKNOWN,
            )?;
            let walker = api.ControlViewWalker().map_err(|_| UNKNOWN)?;
            let mut parent = field.clone();
            let mut document = (field_type == UIA_DocumentControlTypeId).then(|| field.clone());
            for _ in 0..32 {
                parent = walker.GetParentElement(&parent).map_err(|_| UNKNOWN)?;
                if api
                    .CompareElements(&parent, &root)
                    .map_err(|_| UNKNOWN)?
                    .as_bool()
                {
                    require(focus()? == f, CHANGED)?;
                    require(!chromium || document.is_some(), UNKNOWN)?;
                    return Ok(Some((field, document)));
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
        let (field, document) =
            Self::locate(&self.api, f, self.chromium, self.paste_value.is_some())?
                .ok_or(CHANGED)?;
        unsafe {
            require(
                self.api
                    .CompareElements(&field, &self.field)
                    .map_err(|_| CHANGED)?
                    .as_bool(),
                CHANGED,
            )?;
            match (&document, &self.document) {
                (Some(current), Some(initial)) => require(
                    self.api
                        .CompareElements(current, initial)
                        .map_err(|_| CHANGED)?
                        .as_bool(),
                    CHANGED,
                ),
                (None, None) => Ok(()),
                _ => Err(CHANGED.into()),
            }
        }
    }

    fn selection(field: &IUIAutomationElement) -> Check<IUIAutomationTextRange> {
        unsafe {
            let pattern: IUIAutomationTextPattern = field
                .GetCurrentPatternAs(UIA_TextPatternId)
                .map_err(|_| UNKNOWN)?;
            let ranges = pattern.GetSelection().map_err(|_| UNKNOWN)?;
            require(ranges.Length().map_err(|_| UNKNOWN)? == 1, UNKNOWN)?;
            ranges.GetElement(0).map_err(|_| UNKNOWN.into())
        }
    }

    fn paste(&self, f: Focus, req: &Request) -> Check<()> {
        let proof = req.clipboard.ok_or(UNKNOWN)?;
        let initial = self.paste_value.as_ref().ok_or(UNKNOWN)?;
        // The user may still be holding one of the stop-shortcut modifiers.
        let give_up = (Instant::now() + Duration::from_millis(450)).min(req.deadline);
        wait_for_keys(f, give_up)?;
        self.still_here(f)?;
        unsafe {
            require(
                !self
                    .value
                    .CurrentIsReadOnly()
                    .map_err(|_| UNKNOWN)?
                    .as_bool()
                    && self.value.CurrentValue().map_err(|_| UNKNOWN)? == *initial,
                CHANGED,
            )?;
            if let Some(selection) = &self.selection {
                require(
                    selection
                        .Compare(&Self::selection(&self.field)?)
                        .map_err(|_| CHANGED)?
                        .as_bool(),
                    CHANGED,
                )?;
            }
            // Chromium can keep the same renderer HWND when the logical field changes.
            let current = self.api.GetFocusedElement().map_err(|_| CHANGED)?;
            require(
                self.api
                    .CompareElements(&current, &self.field)
                    .map_err(|_| CHANGED)?
                    .as_bool(),
                CHANGED,
            )?;
            // Recheck the original window and our own clipboard immediately before queuing.
            require(
                crate::clipboard::is_current(proof, &req.text)
                    && Instant::now() < req.deadline
                    && focus()? == f,
                CHANGED,
            )?;
            let keys = [
                key(VK_CONTROL, false),
                key(VK_V, false),
                key(VK_V, true),
                key(VK_CONTROL, true),
            ];
            require(
                SendInput(&keys, std::mem::size_of::<INPUT>() as i32) == keys.len() as u32,
                UNVERIFIED,
            )?;
            // Queueing alone cannot prove delivery, and an app can reject a paste.
            let verify_until = (Instant::now() + UIA_VERIFY_TIME).min(req.deadline);
            confirm_input(f, verify_until, || {
                let after = match self.value.CurrentValue() {
                    Ok(value) => value,
                    // A slow provider can time out while the target is applying the paste.
                    Err(error) if error.code().0 as u32 == UIA_E_TIMEOUT => return Ok(false),
                    Err(_) => return Err(UNVERIFIED.into()),
                };
                if after != *initial && after.to_string().contains(req.text.trim_end()) {
                    self.still_here(f).map_err(|_| UNVERIFIED)?;
                    return Ok(true);
                }
                Ok(false)
            })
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

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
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
