//! The pearl panels, charcoal buttons and Segoe UI hierarchy of E Voice v1.1.5.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, DrawTextW,
    EndPaint, ExtSelectClipRgn, FillRect, GetMonitorInfoW, GetStockObject, GradientFill,
    InvalidateRect, MonitorFromPoint, RestoreDC, RoundRect, SaveDC, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, GRADIENT_FILL_RECT_V, GRADIENT_RECT, HBRUSH, HDC, HFONT,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, RGN_AND,
    TRANSPARENT, TRIVERTEX,
};
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETMARGINS, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
    WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetClientRect, GetPropW, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, IsChild, RemovePropW, SendMessageW, SetLayeredWindowAttributes, SetPropW,
    SetWindowPos, BS_OWNERDRAW, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY,
    GWLP_HINSTANCE, HMENU, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOZORDER, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_MOUSEMOVE, WM_SETFONT, WS_CHILD, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const fn rgb(hex: u32) -> COLORREF {
    COLORREF(((hex & 0xFF) << 16) | (hex & 0x00FF00) | ((hex >> 16) & 0xFF))
}

const SURFACE: COLORREF = rgb(0xF0F5F5);
const FIELD: COLORREF = rgb(0xFAFCFC);
const STATUS: COLORREF = rgb(0xDCECEB);
const TEXT: COLORREF = rgb(0x183038);
const MUTED: COLORREF = rgb(0x3C545B);
const ACCENT: COLORREF = rgb(0x1B535D);
const BORDER: COLORREF = rgb(0x798F95);
const DIVIDER: COLORREF = rgb(0xBACCCE);
const ACTION: COLORREF = rgb(0x214C57);
const ACTION_HOVER: COLORREF = rgb(0x2D616D);
const PRESSED: COLORREF = rgb(0x133841);
const ROW_HOVER: COLORREF = rgb(0xE1EEEF);
const ROW_PRESSED: COLORREF = rgb(0xCBDDE0);
const ON_DARK: COLORREF = rgb(0xF6FCFD);
const DISABLED: COLORREF = rgb(0xE3ECEC);
const FOCUS: COLORREF = rgb(0x29737C);
const RECORD: COLORREF = rgb(0x673B46);
const RECORD_HOVER: COLORREF = rgb(0x7A4852);
const ERROR: COLORREF = rgb(0x842E43);

#[derive(Clone, Copy)]
pub struct Dpi(u32);

impl Dpi {
    pub fn new(dpi: u32) -> Self {
        Self(if dpi == 0 { 96 } else { dpi })
    }

    pub fn for_window(hwnd: HWND) -> Self {
        Self::new(unsafe { GetDpiForWindow(hwnd) })
    }

    pub fn px(self, dip: i32) -> i32 {
        (dip * self.0 as i32 + 48) / 96
    }

    pub fn dips(self, pixels: i32) -> i32 {
        (pixels * 96 + self.0 as i32 - 1) / self.0 as i32
    }

    pub fn rect(self, [x, y, width, height]: [i32; 4]) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + width),
            bottom: self.px(y + height),
        }
    }
}

pub fn work_area(anchor: POINT) -> RECT {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1024,
                bottom: 768,
            }
        }
    }
}

pub fn fit(at: POINT, width: i32, height: i32, work: RECT) -> POINT {
    POINT {
        x: at.x.clamp(work.left, (work.right - width).max(work.left)),
        y: at.y.clamp(work.top, (work.bottom - height).max(work.top)),
    }
}

pub unsafe fn track_leave(hwnd: HWND) {
    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Body,
    Title,
    Section,
    Hint,
}

pub(crate) fn font(dpi: Dpi, kind: Font) -> HFONT {
    // Child controls keep references to these shared fonts for the UI thread's lifetime.
    static FONTS: OnceLock<Mutex<HashMap<(u32, Font), HFONT>>> = OnceLock::new();
    let mut fonts = FONTS
        .get_or_init(Default::default)
        .lock()
        .expect("UI fonts");
    *fonts.entry((dpi.0, kind)).or_insert_with(|| {
        let (height, weight) = match kind {
            Font::Title => (25, FW_SEMIBOLD),
            Font::Section => (15, FW_SEMIBOLD),
            Font::Body => (14, FW_NORMAL),
            Font::Hint => (12, FW_NORMAL),
        };
        unsafe {
            CreateFontW(
                -dpi.px(height),
                0,
                0,
                0,
                weight.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                w!("Segoe UI"),
            )
        }
    })
}

#[derive(Clone, Copy)]
pub enum Control {
    Label(Font),
    Button,
    Switch,
    ChoiceList,
    Edit,
    Preview,
    ScrollingPreview,
}

pub unsafe fn place_control(
    parent: HWND,
    id: i32,
    rect: [i32; 4],
    text: PCWSTR,
    kind: Control,
    existing: HWND,
) -> HWND {
    let dpi = Dpi::for_window(parent);
    let rect = dpi.rect(rect);
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let (class, style, face) = match kind {
        Control::Label(face) => (w!("STATIC"), 0, face),
        Control::Button => (w!("BUTTON"), WS_TABSTOP.0 | BS_OWNERDRAW as u32, Font::Body),
        Control::Switch => (
            w!("BUTTON"),
            WS_TABSTOP.0 | windows::Win32::UI::WindowsAndMessaging::BS_AUTOCHECKBOX as u32,
            Font::Body,
        ),
        Control::ChoiceList => {
            use windows::Win32::UI::WindowsAndMessaging::{
                CBS_DROPDOWNLIST, CBS_HASSTRINGS, CBS_OWNERDRAWFIXED,
            };
            (
                w!("COMBOBOX"),
                WS_TABSTOP.0
                    | WS_VSCROLL.0
                    | (CBS_DROPDOWNLIST | CBS_HASSTRINGS | CBS_OWNERDRAWFIXED) as u32,
                Font::Body,
            )
        }
        Control::Edit => (w!("EDIT"), WS_TABSTOP.0 | ES_AUTOHSCROLL as u32, Font::Body),
        Control::Preview => (
            w!("EDIT"),
            WS_TABSTOP.0 | (ES_MULTILINE | ES_READONLY) as u32,
            Font::Body,
        ),
        Control::ScrollingPreview => (
            w!("EDIT"),
            WS_TABSTOP.0 | WS_VSCROLL.0 | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
            Font::Body,
        ),
    };
    let hwnd = if existing.0 == 0 {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            text,
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
            rect.left,
            rect.top,
            width,
            height,
            parent,
            HMENU(id as isize),
            HINSTANCE(GetWindowLongPtrW(parent, GWLP_HINSTANCE)),
            None,
        )
    } else {
        let _ = SetWindowPos(
            existing,
            None,
            rect.left,
            rect.top,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        existing
    };
    if hwnd.0 != 0 {
        SendMessageW(
            hwnd,
            WM_SETFONT,
            WPARAM(font(dpi, face).0 as usize),
            LPARAM(1),
        );
        match kind {
            Control::Button if existing.0 == 0 => {
                let _ = SetWindowSubclass(hwnd, Some(button_proc), 1, 0);
            }
            Control::Switch if existing.0 == 0 => {
                let _ = SetWindowSubclass(hwnd, Some(switch_proc), 1, 0);
            }
            Control::ChoiceList => {
                use windows::Win32::UI::WindowsAndMessaging::CB_SETITEMHEIGHT;
                if existing.0 == 0 {
                    let _ = SetWindowSubclass(hwnd, Some(choice_field_proc), 1, 0);
                }
                SendMessageW(
                    hwnd,
                    CB_SETITEMHEIGHT,
                    WPARAM(0),
                    LPARAM(dpi.px(27) as isize),
                );
                SendMessageW(
                    hwnd,
                    CB_SETITEMHEIGHT,
                    WPARAM(usize::MAX),
                    LPARAM(dpi.px(25) as isize),
                );
            }
            Control::Edit | Control::Preview | Control::ScrollingPreview => {
                let margin = dpi.px(9) as isize;
                SendMessageW(
                    hwnd,
                    EM_SETMARGINS,
                    WPARAM(EC_LEFTMARGIN | EC_RIGHTMARGIN),
                    LPARAM(margin | (margin << 16)),
                );
            }
            _ => {}
        }
    }
    hwnd
}

const EC_LEFTMARGIN: usize = 1;
const EC_RIGHTMARGIN: usize = 2;

const HOVER_PROP: PCWSTR = w!("EVoice.UI.Hover");

unsafe fn draw_choice_field(hwnd: HWND, dc: HDC) {
    use windows::Win32::Graphics::Gdi::{CreatePen, Polyline, PS_SOLID};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    let dpi = Dpi::for_window(hwnd);
    let mut bounds = RECT::default();
    let _ = GetClientRect(hwnd, &mut bounds);
    let brush = CreateSolidBrush(SURFACE);
    FillRect(dc, &bounds, brush);
    let _ = DeleteObject(brush);
    let focused = GetFocus() == hwnd;
    rounded(dc, bounds, dpi.px(7), if focused { FOCUS } else { BORDER });
    let edge = if focused { dpi.px(2) } else { 1 };
    rounded(
        dc,
        RECT {
            left: edge,
            top: edge,
            right: bounds.right - edge,
            bottom: bounds.bottom - edge,
        },
        dpi.px(6),
        FIELD,
    );
    let mut label = vec![0u16; GetWindowTextLengthW(hwnd) as usize + 1];
    let len = GetWindowTextW(hwnd, &mut label) as usize;
    let mut rect = RECT {
        left: dpi.px(12),
        right: bounds.right - dpi.px(31),
        ..bounds
    };
    let old = SelectObject(dc, font(dpi, Font::Body));
    let _ = SetTextColor(dc, TEXT);
    let _ = SetBkMode(dc, TRANSPARENT);
    DrawTextW(
        dc,
        &mut label[..len],
        &mut rect,
        DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    let _ = SelectObject(dc, old);
    let x = bounds.right - dpi.px(16);
    let y = bounds.bottom / 2;
    let pen = CreatePen(PS_SOLID, dpi.px(2), ACCENT);
    let old = SelectObject(dc, pen);
    let _ = Polyline(
        dc,
        &[
            POINT {
                x: x - dpi.px(4),
                y: y - dpi.px(2),
            },
            POINT {
                x,
                y: y + dpi.px(2),
            },
            POINT {
                x: x + dpi.px(4),
                y: y - dpi.px(2),
            },
        ],
    );
    let _ = SelectObject(dc, old);
    let _ = DeleteObject(pen);
}

unsafe extern "system" fn choice_field_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        CB_SETCURSEL, CB_SHOWDROPDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONUP, WM_PAINT, WM_PRINT,
        WM_PRINTCLIENT, WM_SETFOCUS,
    };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            draw_choice_field(hwnd, dc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINT | WM_PRINTCLIENT => {
            draw_choice_field(hwnd, HDC(wp.0 as isize));
            LRESULT(0)
        }
        WM_SETFOCUS | WM_KILLFOCUS | CB_SETCURSEL | CB_SHOWDROPDOWN | WM_KEYUP | WM_LBUTTONUP => {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            let _ = InvalidateRect(hwnd, None, false);
            result
        }
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

pub unsafe fn draw_choice(item: &DRAWITEMSTRUCT) {
    use windows::Win32::UI::Controls::ODS_COMBOBOXEDIT;
    use windows::Win32::UI::WindowsAndMessaging::{CB_GETLBTEXT, CB_GETLBTEXTLEN};
    if item.itemState.0 & ODS_COMBOBOXEDIT.0 != 0 {
        return;
    }
    let dpi = Dpi::for_window(item.hwndItem);
    let selected = item.itemState.0 & ODS_SELECTED.0 != 0;
    let dc = item.hDC;
    let brush = CreateSolidBrush(if selected { ACTION } else { FIELD });
    let _ = FillRect(dc, &item.rcItem, brush);
    let _ = DeleteObject(brush);

    let row = WPARAM(item.itemID as usize);
    let len = SendMessageW(item.hwndItem, CB_GETLBTEXTLEN, row, LPARAM(0)).0;
    if len <= 0 {
        return;
    }
    let mut text = vec![0u16; len as usize + 1];
    let copied = SendMessageW(
        item.hwndItem,
        CB_GETLBTEXT,
        row,
        LPARAM(text.as_mut_ptr() as isize),
    )
    .0;
    if copied <= 0 {
        return;
    }
    let mut rect = item.rcItem;
    rect.left += dpi.px(10);
    rect.right -= dpi.px(10);
    let old = SelectObject(dc, font(dpi, Font::Body));
    let _ = SetBkMode(dc, TRANSPARENT);
    let _ = SetTextColor(dc, if selected { ON_DARK } else { TEXT });
    DrawTextW(
        dc,
        &mut text[..copied as usize],
        &mut rect,
        DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    let _ = SelectObject(dc, old);
}

unsafe fn draw_switch(hwnd: HWND, dc: HDC) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled};
    use windows::Win32::UI::WindowsAndMessaging::BM_GETCHECK;
    let dpi = Dpi::for_window(hwnd);
    let mut bounds = RECT::default();
    let _ = GetClientRect(hwnd, &mut bounds);
    let bg = CreateSolidBrush(SURFACE);
    FillRect(dc, &bounds, bg);
    let _ = DeleteObject(bg);
    let focused = GetFocus() == hwnd;
    let hovered = !GetPropW(hwnd, HOVER_PROP).is_invalid();
    let area = if hovered || focused {
        ROW_HOVER
    } else {
        SURFACE
    };
    rounded(dc, bounds, dpi.px(7), if focused { FOCUS } else { area });
    let inset = dpi.px(2);
    let inner = RECT {
        left: inset,
        top: inset,
        right: bounds.right - inset,
        bottom: bounds.bottom - inset,
    };
    rounded(dc, inner, dpi.px(6), area);
    let checked = SendMessageW(hwnd, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1;
    let y = (bounds.bottom - dpi.px(20)) / 2;
    let right = bounds.right - dpi.px(6);
    let track = RECT {
        left: right - dpi.px(36),
        top: y,
        right,
        bottom: y + dpi.px(20),
    };
    let enabled = IsWindowEnabled(hwnd).as_bool();
    rounded(
        dc,
        track,
        dpi.px(10),
        if !enabled {
            DISABLED
        } else if checked {
            ACTION
        } else {
            BORDER
        },
    );
    let pad = dpi.px(3);
    let diameter = track.bottom - track.top - 2 * pad;
    let x = if checked {
        track.right - pad - diameter
    } else {
        track.left + pad
    };
    rounded(
        dc,
        RECT {
            left: x,
            top: y + pad,
            right: x + diameter,
            bottom: y + pad + diameter,
        },
        diameter / 2,
        ON_DARK,
    );
    let mut label = [0u16; 80];
    let len = GetWindowTextW(hwnd, &mut label) as usize;
    let mut text_area = RECT {
        left: dpi.px(6),
        right: track.left - dpi.px(5),
        ..bounds
    };
    let old = SelectObject(dc, font(dpi, Font::Body));
    let _ = SetBkMode(dc, TRANSPARENT);
    let _ = SetTextColor(dc, if enabled { TEXT } else { MUTED });
    DrawTextW(
        dc,
        &mut label[..len],
        &mut text_area,
        DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    let _ = SelectObject(dc, old);
}

unsafe extern "system" fn switch_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_SETCHECK, WM_ERASEBKGND, WM_KILLFOCUS, WM_PAINT, WM_PRINTCLIENT, WM_SETFOCUS,
    };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            draw_switch(hwnd, dc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            draw_switch(hwnd, HDC(wp.0 as isize));
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SETFOCUS | WM_KILLFOCUS | BM_SETCHECK => {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            let _ = InvalidateRect(hwnd, None, false);
            result
        }
        _ => button_proc(hwnd, msg, wp, lp, id, data),
    }
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE if GetPropW(hwnd, HOVER_PROP).is_invalid() => {
            let _ = SetPropW(hwnd, HOVER_PROP, HANDLE(1));
            track_leave(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
        }
        WM_MOUSELEAVE => {
            let _ = RemovePropW(hwnd, HOVER_PROP);
            let _ = InvalidateRect(hwnd, None, false);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

pub unsafe fn contains(parent: HWND, hwnd: HWND) -> bool {
    parent == hwnd || IsChild(parent, hwnd).as_bool()
}

pub unsafe fn reshape(hwnd: HWND, width: i32, height: i32) {
    let radius = Dpi::for_window(hwnd).px(17) * 2;
    let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
    if SetWindowRgn(hwnd, region, true) == 0 {
        let _ = DeleteObject(region);
    }
}

pub unsafe fn style_panel(hwnd: HWND, opacity: u8) {
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), opacity, LWA_ALPHA);
}

pub unsafe fn paint_panel(
    hwnd: HWND,
    fields: &[[i32; 4]],
    status: Option<[i32; 4]>,
    separator: Option<i32>,
) {
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut paint);
    let mut rect = RECT::default();
    let _ = GetClientRect(hwnd, &mut rect);
    let dpi = Dpi::for_window(hwnd);
    let gradient = [
        TRIVERTEX {
            x: 0,
            y: 0,
            Red: 0xF600,
            Green: 0xFC00,
            Blue: 0xFF00,
            Alpha: 0,
        },
        TRIVERTEX {
            x: rect.right,
            y: rect.bottom,
            Red: 0x8A00,
            Green: 0xA700,
            Blue: 0xAD00,
            Alpha: 0,
        },
    ];
    let clip = CreateRoundRectRgn(
        0,
        0,
        rect.right + 1,
        rect.bottom + 1,
        dpi.px(34),
        dpi.px(34),
    );
    let old_dc = SaveDC(dc);
    let _ = ExtSelectClipRgn(dc, clip, RGN_AND);
    let mesh = GRADIENT_RECT {
        UpperLeft: 0,
        LowerRight: 1,
    };
    let _ = GradientFill(
        dc,
        &gradient,
        std::ptr::from_ref(&mesh).cast(),
        1,
        GRADIENT_FILL_RECT_V,
    );
    let _ = RestoreDC(dc, old_dc);
    let _ = DeleteObject(clip);

    let inset = dpi.px(1);
    let inner = RECT {
        left: inset,
        top: inset,
        right: rect.right - inset,
        bottom: rect.bottom - inset,
    };
    rounded(dc, inner, dpi.px(16), SURFACE);
    if let Some(status) = status {
        rounded(dc, dpi.rect(status), dpi.px(11), STATUS);
    }
    if let Some(y) = separator {
        let line = RECT {
            left: dpi.px(20),
            top: dpi.px(y),
            right: rect.right - dpi.px(20),
            bottom: dpi.px(y) + 1,
        };
        let brush = CreateSolidBrush(DIVIDER);
        let _ = FillRect(dc, &line, brush);
        let _ = DeleteObject(brush);
    }
    for &field in fields {
        let border = dpi.rect(field);
        rounded(dc, border, dpi.px(7), BORDER);
        let inside = RECT {
            left: border.left + 1,
            top: border.top + 1,
            right: border.right - 1,
            bottom: border.bottom - 1,
        };
        rounded(dc, inside, dpi.px(6), FIELD);
    }
    let _ = EndPaint(hwnd, &paint);
}

unsafe fn rounded(dc: HDC, rect: RECT, radius: i32, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
    let _ = RoundRect(
        dc,
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        2 * radius,
        2 * radius,
    );
    let _ = SelectObject(dc, old_pen);
    let _ = SelectObject(dc, old_brush);
    let _ = DeleteObject(brush);
}

#[derive(Clone, Copy)]
pub enum Button {
    Primary,
    Recording,
    Secondary,
    Quiet,
    Website,
    Menu,
    Exit,
}

pub unsafe fn draw_button(item: &DRAWITEMSTRUCT, role: Button, on_status: bool) {
    let dc = item.hDC;
    let dpi = Dpi::for_window(item.hwndItem);
    let mut rect = item.rcItem;
    let hovered = !GetPropW(item.hwndItem, HOVER_PROP).is_invalid();
    let disabled = (item.itemState.0 & ODS_DISABLED.0) != 0;
    let focused =
        (item.itemState.0 & ODS_FOCUS.0) != 0 && (item.itemState.0 & ODS_NOFOCUSRECT.0) == 0;
    let pressed = (item.itemState.0 & ODS_SELECTED.0) != 0;
    let (fill, ink, rim) = if disabled {
        (DISABLED, MUTED, DISABLED)
    } else {
        match role {
            Button::Primary | Button::Recording => {
                let fill = match (role, pressed, hovered) {
                    (_, true, _) => PRESSED,
                    (Button::Recording, _, true) => RECORD_HOVER,
                    (Button::Recording, _, _) => RECORD,
                    (_, _, true) => ACTION_HOVER,
                    _ => ACTION,
                };
                (fill, ON_DARK, fill)
            }
            Button::Secondary => {
                let fill = if pressed {
                    ROW_PRESSED
                } else if hovered {
                    ROW_HOVER
                } else {
                    FIELD
                };
                (fill, TEXT, DIVIDER)
            }
            Button::Quiet | Button::Website | Button::Menu | Button::Exit => {
                let fill = if pressed {
                    ROW_PRESSED
                } else if hovered {
                    ROW_HOVER
                } else {
                    SURFACE
                };
                let ink = if matches!(role, Button::Exit) {
                    ERROR
                } else {
                    TEXT
                };
                (fill, ink, fill)
            }
        }
    };

    let brush = CreateSolidBrush(if on_status { STATUS } else { SURFACE });
    let _ = FillRect(dc, &rect, brush);
    let _ = DeleteObject(brush);
    let radius = dpi.px(8);
    let frame = if focused { FOCUS } else { rim };
    rounded(dc, rect, radius, frame);
    if frame != fill {
        let inset = if focused { dpi.px(2) } else { 1 };
        let inside = RECT {
            left: rect.left + inset,
            top: rect.top + inset,
            right: rect.right - inset,
            bottom: rect.bottom - inset,
        };
        rounded(dc, inside, radius - inset, fill);
    }
    if matches!(role, Button::Website) {
        use windows::Win32::UI::WindowsAndMessaging::{
            DrawIconEx, LoadImageW, DI_NORMAL, HICON, IMAGE_ICON, LR_SHARED,
        };

        let resource = PCWSTR(102usize as *const u16);
        let width = dpi.px(120);
        let height = dpi.px(24);
        let left = rect.left + (rect.right - rect.left - width) / 2;
        let top = rect.top + (rect.bottom - rect.top - height) / 2;
        if let Ok(icon) = crate::branding::instance()
            .and_then(|module| LoadImageW(module, resource, IMAGE_ICON, width, height, LR_SHARED))
        {
            if DrawIconEx(
                dc,
                left,
                top,
                HICON(icon.0),
                width,
                height,
                0,
                None,
                DI_NORMAL,
            )
            .is_ok()
            {
                return;
            }
        }
    }
    let alignment = if matches!(role, Button::Menu | Button::Exit) {
        rect.left += dpi.px(10);
        rect.right -= dpi.px(10);
        DT_LEFT
    } else {
        DT_CENTER
    };
    let len = GetWindowTextLengthW(item.hwndItem) as usize;
    let mut text = vec![0u16; len + 1];
    let len = GetWindowTextW(item.hwndItem, &mut text) as usize;
    let old_font = SelectObject(dc, font(dpi, Font::Body));
    let _ = SetBkMode(dc, TRANSPARENT);
    let _ = SetTextColor(dc, ink);
    DrawTextW(
        dc,
        &mut text[..len],
        &mut rect,
        alignment | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    let _ = SelectObject(dc, old_font);
}

pub enum Tone {
    Body,
    Muted,
    Accent,
    Status,
    Error,
}

pub unsafe fn label_color(wparam: WPARAM, tone: Tone) -> LRESULT {
    static SURFACE_BRUSH: OnceLock<HBRUSH> = OnceLock::new();
    static STATUS_BRUSH: OnceLock<HBRUSH> = OnceLock::new();
    let (ink, paper, brush) = match tone {
        Tone::Body => (TEXT, SURFACE, &SURFACE_BRUSH),
        Tone::Muted => (MUTED, SURFACE, &SURFACE_BRUSH),
        Tone::Accent => (ACCENT, SURFACE, &SURFACE_BRUSH),
        Tone::Status => (ACCENT, STATUS, &STATUS_BRUSH),
        Tone::Error => (ERROR, SURFACE, &SURFACE_BRUSH),
    };
    let dc = HDC(wparam.0 as isize);
    let _ = SetBkMode(dc, TRANSPARENT);
    let _ = SetTextColor(dc, ink);
    LRESULT(brush.get_or_init(|| CreateSolidBrush(paper)).0)
}

pub unsafe fn edit_color(wparam: WPARAM) -> LRESULT {
    static BRUSH: OnceLock<HBRUSH> = OnceLock::new();
    let dc = HDC(wparam.0 as isize);
    let _ = SetTextColor(dc, TEXT);
    let _ = SetBkColor(dc, FIELD);
    LRESULT(BRUSH.get_or_init(|| CreateSolidBrush(FIELD)).0)
}
