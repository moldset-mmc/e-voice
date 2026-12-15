//! Serial access to the native ONNX Runtime engine. One process keeps one
//! session warm. A command that only lists languages never opens the model.
use std::{
    ffi::{c_char, c_void, CStr, CString},
    os::unix::ffi::OsStrExt,
    ptr::NonNull,
    sync::Mutex,
};

extern "C" {
    fn ev_open(path: *const c_char) -> *mut c_void;
    fn ev_close(engine: *mut c_void);
    fn ev_transcribe(
        engine: *mut c_void,
        samples: *const f32,
        len: usize,
        lang: *const c_char,
    ) -> *const c_char;
    fn ev_error() -> *const c_char;
}

fn error() -> String {
    // ev_error points to a thread-local buffer valid until the next C++ call.
    unsafe {
        let p = ev_error();
        if p.is_null() {
            "Speech recognition failed".into()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

struct Engine(NonNull<c_void>);
// SAFETY: The C++ engine has no thread-affine UI or audio resources. All
// accesses, including initialization, are serialized by the mutex below.
unsafe impl Send for Engine {}

impl Engine {
    fn open() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let path = exe
            .parent()
            .ok_or("Cannot locate program directory")?
            .join("model");
        let dir = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // ev_open copies the path synchronously. A successful handle is owned.
        NonNull::new(unsafe { ev_open(dir.as_ptr()) })
            .map(Engine)
            .ok_or_else(error)
    }

    fn recognize(&mut self, part: &[f32], language: &str) -> Result<String, String> {
        let lang = CString::new(language).map_err(|e| e.to_string())?;
        // The slice and C string outlive this synchronous call. Copy the result
        // before any other call can replace the thread-local string.
        unsafe {
            let text = ev_transcribe(self.0.as_ptr(), part.as_ptr(), part.len(), lang.as_ptr());
            if text.is_null() {
                Err(error())
            } else {
                CStr::from_ptr(text)
                    .to_str()
                    .map(str::to_owned)
                    .map_err(|e| e.to_string())
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { ev_close(self.0.as_ptr()) }
    }
}

static CURRENT: Mutex<Option<Engine>> = Mutex::new(None);

pub(crate) fn recognize(part: &[f32], language: &str) -> Result<String, String> {
    let mut state = CURRENT.lock().map_err(|_| "Restart E-Voice")?;
    if state.is_none() {
        *state = Some(Engine::open()?);
    }
    state
        .as_mut()
        .ok_or("Could not open model")?
        .recognize(part, language)
}
