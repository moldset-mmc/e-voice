//! Linux desktop services. Capture stays in memory, never in a temporary WAV.
//! Only the X11 backend can observe the global shortcut and invoke paste.
use std::{
    env,
    ffi::{c_int, c_short},
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::{fs::OpenOptionsExt, io::AsRawFd},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[path = "desktop/x11.rs"]
mod native;

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Toggle,
    Summon(i32, i32),
    Registered { shortcut: bool, triple: bool },
}

pub fn x11() -> bool {
    let present = |name| env::var_os(name).is_some_and(|v| !v.is_empty());
    present("DISPLAY")
        && !present("WAYLAND_DISPLAY")
        && env::var("XDG_SESSION_TYPE").unwrap_or_default() != "wayland"
        && !env::var("GDK_BACKEND")
            .unwrap_or_default()
            .starts_with("wayland")
}

// Keep the modifier mask paired with its settings string; X11's lock
// modifiers are added separately by the passive key grab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shortcut {
    #[default]
    CtrlAlt,
    CtrlShift,
    CtrlAltShift,
}
impl Shortcut {
    pub const ALL: [Self; 3] = [Self::CtrlAlt, Self::CtrlShift, Self::CtrlAltShift];
    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlAlt => "Ctrl+Alt+Space",
            Self::CtrlShift => "Ctrl+Shift+Space",
            Self::CtrlAltShift => "Ctrl+Alt+Shift+Space",
        }
    }
    fn mask(self) -> u16 {
        match self {
            Self::CtrlAlt => 4 | 8,
            Self::CtrlShift => 4 | 1,
            Self::CtrlAltShift => 4 | 8 | 1,
        }
    }
}
pub struct Listener {
    pub events: mpsc::Receiver<Event>,
    pub binding: mpsc::Sender<Shortcut>,
}
pub fn start_events(shortcut: Shortcut) -> Listener {
    let (binding, changes) = mpsc::channel();
    let (tx, rx) = mpsc::sync_channel(8);
    // Resolve the keyboard mapping on the UI thread. The event thread owns
    // a separate XCB connection and never calls into GTK or Xlib.
    if let Some((root, key)) = native::desktop() {
        let sender = tx.clone();
        if thread::Builder::new()
            .name("evoice-x11".into())
            .spawn(move || {
                if native::listen(&sender, root, key, shortcut, changes).is_err() {
                    let _ = sender.try_send(Event::Registered {
                        shortcut: false,
                        triple: false,
                    });
                }
            })
            .is_ok()
        {
            return Listener {
                events: rx,
                binding,
            };
        }
    }
    let _ = tx.try_send(Event::Registered {
        shortcut: false,
        triple: false,
    });
    Listener {
        events: rx,
        binding,
    }
}

pub fn focus() -> u64 {
    native::focus()
}
pub fn paste_if_focused(target: u64) -> bool {
    native::paste(target)
}

// poll(2) keeps cancellation responsive even if a sound server stops responding.
#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}
extern "C" {
    fn poll(fds: *mut PollFd, count: usize, timeout: c_int) -> c_int;
}
fn readable(fd: c_int, timeout: c_int) -> io::Result<bool> {
    let mut p = PollFd {
        fd,
        events: 1,
        revents: 0,
    };
    match unsafe { poll(&mut p, 1, timeout) } {
        -1 => match io::Error::last_os_error() {
            e if e.kind() == io::ErrorKind::Interrupted => Ok(false),
            e => Err(e),
        },
        0 => Ok(false),
        _ => Ok(true), // includes EOF and broken pipes
    }
}
struct Pipe(Child);
impl Pipe {
    fn start(cmd: &mut Command) -> io::Result<Self> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map(Self)
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

const RATE: usize = 16_000;
const MAX_SAMPLES: usize = 300 * RATE;

pub fn record(stop: Arc<AtomicBool>, device: &str) -> Result<Vec<f32>, String> {
    if stop.load(Ordering::Acquire) {
        return Ok(Vec::new());
    }
    let mut cmd = Command::new("parec");
    cmd.args([
        "--raw",
        "--format=s16le",
        "--channels=1",
        "--rate=16000",
        "--latency-msec=35",
        "--process-time-msec=10",
        "--client-name=E-Voice",
        "--stream-name=E-Voice",
    ]);
    if !device.is_empty() {
        cmd.arg(format!("--device={device}"));
    }
    capture(&mut cmd, &stop).map_err(|e| format!("parec: {e}"))
}
fn capture(cmd: &mut Command, stop: &AtomicBool) -> io::Result<Vec<f32>> {
    let mut process = Pipe::start(cmd)?;
    let mut pipe = process
        .0
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("audio pipe"))?;
    let start = Instant::now();
    let mut last_data = start;
    let mut pcm = Vec::with_capacity(5 * RATE);
    let mut bytes = [0_u8; 4096];
    let mut carry = 0;
    while pcm.len() < MAX_SAMPLES && !stop.load(Ordering::Acquire) {
        if last_data.elapsed() > Duration::from_secs(5) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "no microphone samples",
            ));
        }
        if start.elapsed() >= Duration::from_secs(300) {
            break;
        }
        if !readable(pipe.as_raw_fd(), 25)? {
            continue;
        }
        let n = pipe.read(&mut bytes[carry..])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "audio disconnected",
            ));
        }
        last_data = Instant::now();
        let total = n + carry;
        let samples = bytes[..total].chunks_exact(2).take(MAX_SAMPLES - pcm.len());
        pcm.extend(samples.map(|v| i16::from_le_bytes([v[0], v[1]]) as f32 / 32768.0));
        carry = total % 2;
        if carry != 0 {
            bytes[0] = bytes[total - 1];
        }
    }
    Ok(pcm)
}

pub fn devices() -> Vec<(String, String)> {
    // Keep translations in UTF-8 and parse the stable field names in the C locale.
    let mut cmd = Command::new("pactl");
    cmd.env("LC_ALL", "C.UTF-8").args(["list", "sources"]);
    let Ok(mut process) = Pipe::start(&mut cmd) else {
        return vec![];
    };
    let Some(mut stream) = process.0.stdout.take() else {
        return vec![];
    };
    let start = Instant::now();
    let mut bytes = vec![];
    let mut buf = [0; 8192];
    while start.elapsed() < Duration::from_millis(900) && bytes.len() < 2_000_000 {
        match readable(stream.as_raw_fd(), 25) {
            Ok(false) => continue,
            Ok(true) => match stream.read(&mut buf) {
                Ok(0) => return parse_devices(&String::from_utf8_lossy(&bytes)),
                Ok(n) => bytes.extend_from_slice(&buf[..n]),
                Err(_) => break,
            },
            Err(_) => break,
        }
    }
    vec![]
}
fn parse_devices(text: &str) -> Vec<(String, String)> {
    text.split("Source #")
        .skip(1)
        .filter_map(|section| {
            let field = |label| {
                section
                    .lines()
                    .find_map(|s| s.trim_start().strip_prefix(label).map(str::trim))
            };
            let id = field("Name:")?;
            // Monitor sources capture the speakers, not the microphone.
            if id.is_empty()
                || id.ends_with(".monitor")
                || field("Monitor of Sink:")
                    .is_some_and(|m| m != "n/a" && m != "(null)" && !m.is_empty())
            {
                return None;
            }
            let desc = field("Description:")
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            Some((id.to_owned(), desc.to_owned()))
        })
        .collect()
}

const MARKER: &str = "X-EVoice-Managed=true";
fn autostart_path() -> Option<PathBuf> {
    let absolute = |key| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base =
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|p| p.join(".config")))?;
    Some(base.join("autostart/online.evectum.EVoice.desktop"))
}
pub fn autostart_enabled() -> bool {
    autostart_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .is_some_and(|s| {
            s.lines().any(|l| l == MARKER)
                && !s
                    .lines()
                    .any(|l| l == "Hidden=true" || l == "X-GNOME-Autostart-enabled=false")
        })
}
pub fn set_autostart(enable: bool) -> Result<(), String> {
    let path = autostart_path().ok_or("Missing XDG configuration directory")?;
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    change_autostart(&path, &exe, enable).map_err(|e| e.to_string())
}
fn entry(executable: &Path) -> io::Result<String> {
    let exe = executable
        .to_str()
        .filter(|s| executable.is_absolute() && !s.chars().any(char::is_control))
        .ok_or_else(|| io::Error::other("invalid executable path"))?;
    // Desktop Entry Exec quoting is applied after general string escaping.
    let mut arg = String::new();
    for c in exe.chars() {
        match c {
            '"' | '`' | '$' | '\\' => arg.push('\\'),
            '%' => arg.push('%'),
            _ => (),
        }
        arg.push(c);
    }
    let arg = arg.replace('\\', "\\\\");
    Ok(format!("[Desktop Entry]\nType=Application\nName=E-Voice\nExec=\"{arg}\"\nTerminal=false\n{MARKER}\n"))
}
fn change_autostart(path: &Path, exe: &Path, enable: bool) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && fs::read_to_string(path)?.lines().any(|l| l == MARKER) => {
            if !enable {
                return fs::remove_file(path);
            }
        }
        Ok(_) => return Err(io::Error::other("unmanaged startup entry")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !enable {
                return Ok(());
            }
        }
        Err(e) => return Err(e),
    }
    let content = entry(exe)?;
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| io::Error::other("invalid path"))?,
    )?;
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_output_monitors() {
        let src="Source #1\n Name: hdmi.monitor\n Description: Desktop\nSource #2\n Name: out\n Monitor of Sink: 4\nSource #3\n Name: mic\n Description: Микрофон\n Monitor of Sink: n/a\nSource #4\n Name: usb";
        assert_eq!(
            parse_devices(src),
            vec![
                ("mic".into(), "Микрофон".into()),
                ("usb".into(), "usb".into())
            ]
        );
    }
    #[test]
    fn desktop_exec_quoting() {
        let value = entry(Path::new("/tmp/Foo 10%/$Test/evoice")).unwrap();
        assert!(value.contains("Exec=\"/tmp/Foo 10%%/\\\\$Test/evoice\"\n"));
        assert!(entry(Path::new("/tmp/bad\nExec=other")).is_err());
    }
    #[test]
    fn own_autostart_entry_only() {
        let dir = env::temp_dir().join(format!(
            "ev-linux-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("example.desktop");
        let exe = Path::new("/tmp/Voice App/evoice");
        change_autostart(&path, exe, true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), entry(exe).unwrap());
        change_autostart(&path, exe, false).unwrap();
        assert!(!path.exists());
        fs::write(&path, "Unrelated\n").unwrap();
        assert!(change_autostart(&path, exe, false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "Unrelated\n");
        fs::remove_file(&path).unwrap();
        fs::remove_dir(&dir).unwrap();
    }
    #[test]
    fn disconnected_input_is_not_a_successful_recording() {
        let mut cmd = Command::new("/bin/true");
        assert!(capture(&mut cmd, &AtomicBool::new(false)).is_err());
    }
    #[test]
    fn stop_interrupts_a_stalled_audio_pipe() {
        let mut cmd = Command::new("sleep");
        cmd.arg("10");
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let worker = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            s.store(true, Ordering::Release);
        });
        let start = Instant::now();
        assert_eq!(capture(&mut cmd, &stop).unwrap().len(), 0);
        worker.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
