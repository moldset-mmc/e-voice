//! XCB owns global event delivery, independently of GTK's event queue.
//! XI2 raw button notifications leave the original mouse event untouched.
use super::{readable, x11, Event, Shortcut};
use std::{
    ffi::{c_char, c_int, c_uint, c_ulong, c_void},
    ptr,
    sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError},
};

type Dpy = *mut c_void;
#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XOpenDisplay(name: *const c_char) -> Dpy;
    fn XCloseDisplay(display: Dpy) -> c_int;
    fn XDefaultRootWindow(display: Dpy) -> c_ulong;
    fn XGetInputFocus(display: Dpy, window: *mut c_ulong, revert: *mut c_int) -> c_int;
    fn XKeysymToKeycode(display: Dpy, keysym: c_ulong) -> u8;
    fn XQueryPointer(
        display: Dpy,
        window: c_ulong,
        root: *mut c_ulong,
        child: *mut c_ulong,
        x: *mut c_int,
        y: *mut c_int,
        wx: *mut c_int,
        wy: *mut c_int,
        state: *mut c_uint,
    ) -> c_int;
    fn XSync(display: Dpy, discard: c_int) -> c_int;
}

#[link(name = "libXtst.so.6", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn XTestQueryExtension(
        display: Dpy,
        event: *mut c_int,
        error: *mut c_int,
        major: *mut c_int,
        minor: *mut c_int,
    ) -> c_int;
    fn XTestFakeKeyEvent(display: Dpy, key: c_uint, pressed: c_int, delay: c_ulong) -> c_int;
}

struct Display(Dpy);
impl Display {
    fn open() -> Option<Self> {
        if !x11() {
            return None;
        }
        let p = unsafe { XOpenDisplay(ptr::null()) };
        (!p.is_null()).then(|| Self(p))
    }
    fn focused(&self) -> c_ulong {
        let mut w = 0;
        let mut revert = 0;
        unsafe {
            if XGetInputFocus(self.0, &mut w, &mut revert) == 0
                || w <= 1
                || w == XDefaultRootWindow(self.0)
            {
                return 0;
            }
        }
        w
    }
}
impl Drop for Display {
    fn drop(&mut self) {
        unsafe {
            XCloseDisplay(self.0);
        }
    }
}

pub(super) fn desktop() -> Option<(u32, u8)> {
    let d = Display::open()?;
    unsafe { Some((XDefaultRootWindow(d.0) as u32, XKeysymToKeycode(d.0, 0x20))) }
}
pub(super) fn focus() -> u64 {
    Display::open().map(|d| d.focused() as u64).unwrap_or(0)
}
pub(super) fn paste(target: u64) -> bool {
    if target <= 1 {
        return false;
    }
    let Some(d) = Display::open() else {
        return false;
    };
    // Reject an ambiguous paste if the user is typing a modifier chord,
    // pressing a pointer button or has switched windows while decoding.
    unsafe {
        let (mut ev, mut err, mut major, mut minor) = (0, 0, 0, 0);
        if XTestQueryExtension(d.0, &mut ev, &mut err, &mut major, &mut minor) == 0 {
            return false;
        }
        let ctrl = XKeysymToKeycode(d.0, 0xffe3) as u32;
        let v = XKeysymToKeycode(d.0, 0x76) as u32;
        if ctrl == 0 || v == 0 {
            return false;
        }
        let (mut root, mut child, mut x, mut y, mut wx, mut wy, mut state) = (0, 0, 0, 0, 0, 0, 0);
        if XQueryPointer(
            d.0,
            XDefaultRootWindow(d.0),
            &mut root,
            &mut child,
            &mut x,
            &mut y,
            &mut wx,
            &mut wy,
            &mut state,
        ) == 0
            || state & !(2 | 16) != 0
            || d.focused() as u64 != target
        {
            return false;
        }
        if XTestFakeKeyEvent(d.0, ctrl, 1, 0) == 0 {
            return false;
        }
        let pressed = XTestFakeKeyEvent(d.0, v, 1, 0) != 0;
        let released = XTestFakeKeyEvent(d.0, v, 0, 0) != 0;
        let reset = XTestFakeKeyEvent(d.0, ctrl, 0, 0) != 0;
        XSync(d.0, 0);
        pressed && released && reset
    }
}

#[repr(C)]
struct Cookie {
    sequence: u32,
}
#[repr(C)]
struct Extension {
    name: *const c_char,
    global_id: c_int,
}
#[repr(C)]
struct XiMask {
    device: u16,
    words: u16,
    bits: u32,
}

#[link(name = "libxcb.so.1", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn xcb_connect(name: *const c_char, screen: *mut c_int) -> Dpy;
    fn xcb_disconnect(conn: Dpy);
    fn xcb_connection_has_error(conn: Dpy) -> c_int;
    fn xcb_get_file_descriptor(conn: Dpy) -> c_int;
    fn xcb_grab_key_checked(
        conn: Dpy,
        owner_events: u8,
        window: u32,
        modifiers: u16,
        key: u8,
        pointer_mode: u8,
        keyboard_mode: u8,
    ) -> Cookie;
    fn xcb_ungrab_key_checked(conn: Dpy, key: u8, window: u32, modifiers: u16) -> Cookie;
    fn xcb_request_check(conn: Dpy, request: Cookie) -> *mut u8;
    fn xcb_get_extension_data(conn: Dpy, ext: *mut Extension) -> *const u8;
    fn xcb_poll_for_event(conn: Dpy) -> *mut u8;
    fn xcb_query_pointer(conn: Dpy, window: u32) -> Cookie;
    fn xcb_query_pointer_reply(conn: Dpy, cookie: Cookie, err: *mut *mut u8) -> *mut u8;
    fn free(p: *mut c_void);
}
#[link(name = "libxcb-xinput.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    static mut xcb_input_id: Extension;
    fn xcb_input_xi_query_version(conn: Dpy, major: u16, minor: u16) -> Cookie;
    fn xcb_input_xi_query_version_reply(conn: Dpy, cookie: Cookie, err: *mut *mut u8) -> *mut u8;
    fn xcb_input_xi_select_events_checked(
        conn: Dpy,
        window: u32,
        count: u16,
        mask: *const XiMask,
    ) -> Cookie;
}

struct Connection(Dpy);
impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            xcb_disconnect(self.0);
        }
    }
}
// XCB returns malloc-owned packets. Access only defined fields in their
// first 32 bytes in native byte order, never padding or variable payloads.
struct Packet(*mut u8);
impl Packet {
    fn new(p: *mut u8) -> Option<Self> {
        (!p.is_null()).then(|| Self(p))
    }
    fn byte(&self, n: usize) -> u8 {
        unsafe { self.0.add(n).read() }
    }
    fn short(&self, n: usize) -> u16 {
        unsafe { self.0.add(n).cast::<u16>().read_unaligned() }
    }
    fn word(&self, n: usize) -> u32 {
        unsafe { self.0.add(n).cast::<u32>().read_unaligned() }
    }
}
impl Drop for Packet {
    fn drop(&mut self) {
        unsafe {
            free(self.0.cast());
        }
    }
}
impl Connection {
    fn check(&self, req: Cookie) -> bool {
        unsafe {
            Packet::new(xcb_request_check(self.0, req)).is_none()
                && xcb_connection_has_error(self.0) == 0
        }
    }
    fn bind(&self, root: u32, key: u8, shortcut: Shortcut) -> bool {
        if key == 0 {
            return false;
        }
        for locks in [0, 2, 16, 18] {
            if !self.check(unsafe {
                xcb_grab_key_checked(self.0, 0, root, shortcut.mask() | locks, key, 1, 1)
            }) {
                // A partial registration is misleading with Caps/Num Lock.
                self.unbind(root, key, shortcut);
                return false;
            }
        }
        true
    }
    fn unbind(&self, root: u32, key: u8, shortcut: Shortcut) {
        for locks in [0, 2, 16, 18] {
            self.check(unsafe {
                xcb_ungrab_key_checked(self.0, key, root, shortcut.mask() | locks)
            });
        }
    }
    fn subscribe_button(&self, root: u32) -> Option<u8> {
        unsafe {
            let ext = xcb_get_extension_data(self.0, ptr::addr_of_mut!(xcb_input_id));
            if ext.is_null() || *ext.add(8) == 0 {
                return None;
            }
            let opcode = *ext.add(9);
            let req = xcb_input_xi_query_version(self.0, 2, 0);
            let reply = Packet::new(xcb_input_xi_query_version_reply(
                self.0,
                req,
                ptr::null_mut(),
            ))?;
            if reply.short(8) < 2 {
                return None;
            }
            let mask = XiMask {
                device: 1,
                words: 1,
                bits: 1 << 15,
            }; // All master devices, RawButtonPress
            self.check(xcb_input_xi_select_events_checked(self.0, root, 1, &mask))
                .then_some(opcode)
        }
    }
    fn position(&self, root: u32) -> Option<(i32, i32)> {
        unsafe {
            let req = xcb_query_pointer(self.0, root);
            let p = Packet::new(xcb_query_pointer_reply(self.0, req, ptr::null_mut()))?;
            (p.byte(1) != 0).then(|| (p.short(16) as i16 as i32, p.short(18) as i16 as i32))
        }
    }
}

#[derive(Default)]
struct Clicks {
    count: u8,
    start: u32,
    x: i32,
    y: i32,
}
impl Clicks {
    fn hit(&mut self, time: u32, x: i32, y: i32) -> Option<Event> {
        if self.count == 0
            || time.wrapping_sub(self.start) > 750
            || self.x.abs_diff(x) > 6
            || self.y.abs_diff(y) > 6
        {
            *self = Self {
                count: 1,
                start: time,
                x,
                y,
            };
            return None;
        }
        self.count += 1;
        if self.count == 3 {
            self.count = 0;
            return Some(Event::Summon(x, y));
        }
        None
    }
}
pub(super) fn listen(
    tx: &SyncSender<Event>,
    root: u32,
    key: u8,
    mut shortcut: Shortcut,
    changes: Receiver<Shortcut>,
) -> Result<(), ()> {
    let ptr = unsafe { xcb_connect(ptr::null(), ptr::null_mut()) };
    if ptr.is_null() {
        return Err(());
    }
    let c = Connection(ptr);
    if unsafe { xcb_connection_has_error(ptr) } != 0 {
        return Err(());
    }
    let fd = unsafe { xcb_get_file_descriptor(ptr) };
    if fd < 0 {
        return Err(());
    }
    let xi = c.subscribe_button(root);
    let mut registered = c.bind(root, key, shortcut);
    let notify = |bound| {
        tx.send(Event::Registered {
            shortcut: bound,
            triple: xi.is_some(),
        })
        .map_err(|_| ())
    };
    notify(registered)?;
    let mut click = Clicks::default();
    let mut release = None;
    let mut held = false;
    loop {
        match changes.try_recv() {
            Ok(next) if next != shortcut || !registered => {
                if registered {
                    c.unbind(root, key, shortcut);
                }
                shortcut = next;
                registered = c.bind(root, key, shortcut);
                notify(registered)?;
                held = false;
                release = None;
            }
            Err(TryRecvError::Disconnected) => return Ok(()),
            _ => (),
        }
        while let Some(p) = Packet::new(unsafe { xcb_poll_for_event(ptr) }) {
            // Ignore synthetic SendEvent packets. X11 key auto-repeat emits
            // a release/press pair sharing one timestamp.
            let event = match p.byte(0) {
                2 if registered
                    && p.byte(1) == key
                    && (p.short(28) & !(2 | 16)) == shortcut.mask() =>
                {
                    let fresh = !held && release != Some(p.word(4));
                    held = true;
                    fresh.then_some(Event::Toggle)
                }
                3 if p.byte(1) == key => {
                    release = Some(p.word(4));
                    held = false;
                    None
                }
                35 if Some(p.byte(1)) == xi && p.short(8) == 15 => {
                    if p.word(16) == 1 {
                        c.position(root)
                            .and_then(|(x, y)| click.hit(p.word(12), x, y))
                    } else {
                        click.count = 0;
                        None
                    }
                }
                _ => None,
            };
            if let Some(e) = event {
                if matches!(tx.try_send(e), Err(TrySendError::Disconnected(_))) {
                    return Ok(());
                }
            }
        }
        if unsafe { xcb_connection_has_error(ptr) } != 0 {
            return Err(());
        }
        readable(fd, 100).map_err(|_| ())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_local_clicks_and_no_fourth_retrigger() {
        let mut h = Clicks::default();
        assert_eq!(h.hit(1, 10, 10), None);
        assert_eq!(h.hit(200, 12, 13), None);
        assert_eq!(h.hit(400, 10, 12), Some(Event::Summon(10, 12)));
        assert_eq!(h.hit(530, 10, 12), None);
    }
    #[test]
    fn movement_and_slow_clicks_reset_the_gesture() {
        let mut h = Clicks::default();
        for (t, x) in [(1, 10), (50, 20), (80, 20), (1000, 20), (1100, 20)] {
            assert_eq!(h.hit(t, x, 90), None);
        }
    }
    #[test]
    fn x11_timestamp_rollover() {
        let mut h = Clicks::default();
        assert_eq!(h.hit(u32::MAX - 200, 17, 1), None);
        assert_eq!(h.hit(u32::MAX - 100, 17, 1), None);
        assert_eq!(h.hit(70, 17, 1), Some(Event::Summon(17, 1)));
    }
    #[test]
    #[ignore = "Requires a fresh, isolated Xvfb server with no other clients"]
    fn virtual_display() {
        use std::{env, ffi::c_long, sync::mpsc, thread, time::Duration};
        extern "C" {
            fn XQueryTree(
                d: Dpy,
                w: c_ulong,
                root: *mut c_ulong,
                parent: *mut c_ulong,
                children: *mut *mut c_ulong,
                count: *mut c_uint,
            ) -> c_int;
            fn XFree(data: *mut c_void) -> c_int;
            fn XCreateSimpleWindow(
                d: Dpy,
                parent: c_ulong,
                x: c_int,
                y: c_int,
                w: c_uint,
                h: c_uint,
                border_width: c_uint,
                border: c_ulong,
                background: c_ulong,
            ) -> c_ulong;
            fn XMapWindow(d: Dpy, w: c_ulong) -> c_int;
            fn XSetInputFocus(d: Dpy, w: c_ulong, revert: c_int, time: c_ulong) -> c_int;
            fn XSelectInput(d: Dpy, w: c_ulong, mask: c_long) -> c_int;
            fn XCheckTypedWindowEvent(d: Dpy, w: c_ulong, kind: c_int, event: *mut c_long)
                -> c_int;
            fn XTestFakeButtonEvent(
                d: Dpy,
                button: c_uint,
                pressed: c_int,
                delay: c_ulong,
            ) -> c_int;
            fn XTestFakeMotionEvent(
                d: Dpy,
                screen: c_int,
                x: c_int,
                y: c_int,
                delay: c_ulong,
            ) -> c_int;
        }

        // Never send test inputs to the developer's regular desktop.
        assert_eq!(env::var("EVOICE_XVFB_TEST").as_deref(), Ok("1"));
        let auth = env::var("XAUTHORITY").unwrap_or_default();
        assert!(
            auth.contains("/xvfb-run.") && auth.ends_with("/Xauthority"),
            "Use xvfb-run -a, not a desktop session"
        );
        let d = Display::open().expect("Cannot open test display");
        let (root, space) = desktop().unwrap();
        let wait = Duration::from_secs(5);
        unsafe {
            let (mut r, mut parent, mut children, mut count) = (0, 0, ptr::null_mut(), 0);
            assert_ne!(
                XQueryTree(
                    d.0,
                    root.into(),
                    &mut r,
                    &mut parent,
                    &mut children,
                    &mut count
                ),
                0
            );
            if !children.is_null() {
                XFree(children.cast());
            }
            assert_eq!(
                count, 0,
                "The isolated server must have no existing windows"
            );
            let win = |x| {
                let w = XCreateSimpleWindow(d.0, root.into(), x, 10, 100, 100, 0, 0, 0);
                XMapWindow(d.0, w);
                w
            };
            let (a, b) = (win(10), win(170));
            XSetInputFocus(d.0, a, 2, 0);
            XSync(d.0, 0);
            assert_eq!(focus(), a as u64);
            let (tx, rx) = mpsc::sync_channel(8);
            let (signal, changes) = mpsc::channel();
            thread::spawn(move || {
                listen(&tx, root, space, Shortcut::default(), changes).unwrap();
            });
            let registered = Event::Registered {
                shortcut: true,
                triple: true,
            };
            assert_eq!(rx.recv_timeout(wait).unwrap(), registered);
            // An independent client must be unable to acquire the same shortcut.
            let other = Connection(xcb_connect(ptr::null(), ptr::null_mut()));
            assert!(!other.0.is_null() && xcb_connection_has_error(other.0) == 0);
            assert!(!other.bind(root, space, Shortcut::CtrlAlt));
            let ctrl = XKeysymToKeycode(d.0, 0xffe3);
            let alt = XKeysymToKeycode(d.0, 0xffe9);
            for k in [ctrl, alt, space] {
                assert_ne!(XTestFakeKeyEvent(d.0, k.into(), 1, 0), 0);
            }
            for k in [space, alt, ctrl] {
                assert_ne!(XTestFakeKeyEvent(d.0, k.into(), 0, 0), 0);
            }
            XSync(d.0, 0);
            assert_eq!(rx.recv_timeout(wait), Ok(Event::Toggle));
            signal.send(Shortcut::CtrlShift).unwrap();
            assert_eq!(rx.recv_timeout(wait).unwrap(), registered);
            assert!(other.bind(root, space, Shortcut::CtrlAlt));
            other.unbind(root, space, Shortcut::CtrlAlt);
            let shift = XKeysymToKeycode(d.0, 0xffe1);
            for modifier in [alt, shift] {
                for key in [ctrl, modifier, space] {
                    assert_ne!(XTestFakeKeyEvent(d.0, key.into(), 1, 0), 0);
                }
                for key in [space, modifier, ctrl] {
                    assert_ne!(XTestFakeKeyEvent(d.0, key.into(), 0, 0), 0);
                }
                XSync(d.0, 0);
                if modifier == alt {
                    assert_eq!(
                        rx.recv_timeout(Duration::from_millis(250)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    );
                } else {
                    assert_eq!(rx.recv_timeout(wait), Ok(Event::Toggle));
                }
            }
            assert_ne!(XTestFakeMotionEvent(d.0, -1, 40, 65, 0), 0);
            for _ in 0..3 {
                assert_ne!(XTestFakeButtonEvent(d.0, 1, 1, 0), 0);
                assert_ne!(XTestFakeButtonEvent(d.0, 1, 0, 0), 0);
            }
            XSync(d.0, 0);
            assert_eq!(rx.recv_timeout(wait), Ok(Event::Summon(40, 65)));

            XSelectInput(d.0, b, 1); // KeyPressMask
            XSetInputFocus(d.0, b, 2, 0);
            XSync(d.0, 0);
            assert!(!paste(a as u64), "Reject a stale target");
            assert!(paste(b as u64));
            XSync(d.0, 0);
            // Two key presses (Ctrl and V) should reach only the new focus.
            let mut event = [0 as c_long; 24];
            for _ in 0..2 {
                assert_ne!(XCheckTypedWindowEvent(d.0, b, 2, event.as_mut_ptr()), 0);
            }
            assert_eq!(XCheckTypedWindowEvent(d.0, b, 2, event.as_mut_ptr()), 0);
        }
    }
}
