use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Mutex;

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
    unsafe {
        let p = ev_error();
        if p.is_null() {
            "Speech recognition failed".into()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

struct Engine {
    dir: CString,
    handle: NonNull<c_void>,
}
// The C++ engine has no thread-affine UI or audio resources. All calls
// including creation and destruction are serialized by the same mutex.
unsafe impl Send for Engine {}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { ev_close(self.handle.as_ptr()) }
    }
}
static CURRENT: Mutex<Option<Engine>> = Mutex::new(None);

fn run(wav: &str, language: &str, resources: &str) -> Result<String, String> {
    let samples = super::load(Path::new(wav))?;
    let dir = CString::new(format!("{resources}/model")).map_err(|e| e.to_string())?;
    let mut state = CURRENT.lock().map_err(|_| "Restart E Voice")?;
    super::decode(&samples, language, |part, language| {
        if state.as_ref().map(|x| &x.dir) != Some(&dir) {
            let handle = NonNull::new(unsafe { ev_open(dir.as_ptr()) }).ok_or_else(error)?;
            *state = Some(Engine {
                dir: dir.clone(),
                handle,
            });
        }
        let engine = state.as_ref().ok_or("Engine not loaded")?;
        let lang = CString::new(language).map_err(|e| e.to_string())?;
        unsafe {
            let text = ev_transcribe(
                engine.handle.as_ptr(),
                part.as_ptr(),
                part.len(),
                lang.as_ptr(),
            );
            if text.is_null() {
                Err(error())
            } else {
                Ok(CStr::from_ptr(text).to_string_lossy().into_owned())
            }
        }
    })
}

/// # Safety
/// Each pointer must be null or a valid UTF-8 C string for this call.
#[no_mangle]
pub unsafe extern "C" fn evoice_transcribe(
    wav: *const c_char,
    language: *const c_char,
    resource: *const c_char,
) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let read = |p: *const c_char| {
            if p.is_null() {
                return Err("Missing parameter".to_string());
            }
            CStr::from_ptr(p).to_str().map_err(|e| e.to_string())
        };
        run(read(wav)?, read(language)?, read(resource)?)
    });
    let out = match result {
        Ok(Ok(text)) => format!("OK:{text}"),
        Ok(Err(err)) => format!("ERR:{err}"),
        Err(_) => "ERR:Internal audio error".into(),
    };
    CString::new(out.replace('\0', ""))
        .unwrap_or_default()
        .into_raw()
}

/// # Safety
/// Free exactly one result returned by evoice_transcribe, or pass null.
#[no_mangle]
pub unsafe extern "C" fn evoice_free(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p))
    }
}
