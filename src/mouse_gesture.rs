//! Passive triple-click detection. The hook never consumes mouse events.
use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, GetWindowThreadProcessId, PeekMessageW, PostMessageW,
    PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WindowFromPoint, MSG,
    MSLLHOOKSTRUCT, PM_NOREMOVE, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN,
};

#[derive(Default)]
struct Clicks {
    down: Option<(POINT, u32)>,
    last: Option<(POINT, u32)>,
    count: u8,
}

fn near(a: POINT, b: POINT, distance: u32) -> bool {
    a.x.abs_diff(b.x) <= distance && a.y.abs_diff(b.y) <= distance
}

impl Clicks {
    fn press(&mut self, point: POINT, time: u32) {
        self.down = Some((point, time));
    }

    fn move_to(&mut self, point: POINT, distance: u32) {
        if self
            .down
            .is_some_and(|(start, _)| !near(point, start, distance))
        {
            *self = Self::default();
        }
    }

    fn release(&mut self, point: POINT, time: u32, interval: u32, distance: u32) -> bool {
        if !self.down.take().is_some_and(|(start, pressed)| {
            time.wrapping_sub(pressed) <= interval && near(point, start, distance)
        }) {
            *self = Self::default();
            return false;
        }
        self.count = if self.last.is_some_and(|(prev, when)| {
            time.wrapping_sub(when) <= interval && near(point, prev, distance)
        }) {
            self.count + 1
        } else {
            1
        };
        if self.count == 3 {
            *self = Self::default();
            return true;
        }
        self.last = Some((point, time));
        false
    }
}

struct Listener {
    target: HWND,
    message: u32,
    interval: u32,
    distance: u32,
    clicks: Clicks,
}

thread_local! {
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

pub(crate) struct Gesture {
    thread_id: u32,
    worker: Option<JoinHandle<()>>,
}

impl Gesture {
    pub fn start(target: HWND, message: u32) -> Result<Self, String> {
        let (ready, started) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("triple-click".into())
            .spawn(move || unsafe {
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                LISTENER.with(|slot| {
                    slot.replace(Some(Listener {
                        target,
                        message,
                        interval: GetDoubleClickTime().max(600),
                        distance: ((GetDpiForSystem() * 12 + 48) / 96).max(12),
                        clicks: Clicks::default(),
                    }));
                });
                let hook = crate::branding::instance().and_then(|instance| {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(callback), instance, 0)
                });
                match hook {
                    Ok(hook) => {
                        if ready.send(Ok(GetCurrentThreadId())).is_ok() {
                            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
                        }
                        let _ = UnhookWindowsHookEx(hook);
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error.to_string()));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let thread_id = started
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "Не удалось включить тройной щелчок.".to_string())??;
        Ok(Self {
            thread_id,
            worker: Some(worker),
        })
    }
}

impl Drop for Gesture {
    fn drop(&mut self) {
        unsafe {
            let posted = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)).is_ok();
            if let Some(worker) = self.worker.take() {
                if posted || worker.is_finished() {
                    let _ = worker.join();
                }
            }
        }
    }
}

unsafe extern "system" fn callback(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let event = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        LISTENER.with(|slot| {
            let Ok(mut state) = slot.try_borrow_mut() else {
                return;
            };
            let Some(listener) = state.as_mut() else {
                return;
            };
            match wparam.0 as u32 {
                WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    let mut pid = 0;
                    let hit = WindowFromPoint(event.pt);
                    let _ = GetWindowThreadProcessId(hit, Some(&mut pid));
                    if pid == 0 || pid == std::process::id() {
                        listener.clicks = Clicks::default();
                    } else if wparam.0 as u32 == WM_LBUTTONDOWN {
                        listener.clicks.press(event.pt, event.time);
                    } else if listener.clicks.release(
                        event.pt,
                        event.time,
                        listener.interval,
                        listener.distance,
                    ) {
                        let _ = PostMessageW(
                            listener.target,
                            listener.message,
                            WPARAM(event.pt.x as isize as usize),
                            LPARAM(event.pt.y as isize),
                        );
                    }
                }
                WM_MOUSEMOVE => listener.clicks.move_to(event.pt, listener.distance),
                WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL => {
                    listener.clicks = Clicks::default()
                }
                _ => {}
            }
        });
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_clicks_summon_once_including_across_tick_wrap() {
        let mut detector = Clicks::default();
        let origin = POINT { x: -110, y: 20 };
        for i in 0..4 {
            let time = (u32::MAX - 125).wrapping_add(i * 100);
            detector.press(origin, time);
            assert_eq!(
                detector.release(origin, time.wrapping_add(20), 600, 12),
                i == 2
            );
        }
    }

    #[test]
    fn a_drag_or_pause_breaks_the_sequence() {
        let mut detector = Clicks::default();
        let p = POINT::default();
        detector.press(p, 1);
        assert!(!detector.release(p, 20, 600, 12));
        detector.press(p, 200);
        detector.move_to(POINT { x: 100, y: 0 }, 12);
        assert!(!detector.release(p, 300, 600, 12));
        detector.press(p, 400);
        assert!(!detector.release(p, 420, 600, 12));
        detector.press(p, 1200);
        assert!(!detector.release(p, 1210, 600, 12));
        assert_eq!(detector.count, 1);
    }
}
