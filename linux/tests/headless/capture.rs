// Test adapter for E-Voice's actual recorder. The runtime environment points
// exclusively at a pair of mock commands. No access to physical devices.
#![allow(dead_code)]
#[path = "src/bridge.rs"]
mod bridge;
#[path = "src/core.rs"]
mod core;
#[path = "src/desktop.rs"]
mod desktop;
#[path = "src/segmentation.rs"]
mod segmentation;
#[path = "src/wav.rs"]
mod wav;
pub use core::{MAX_SAMPLES, RATE};
use std::{
    env,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
fn main() {
    let ready = PathBuf::from(env::var_os("EV_READY").expect("mock required"));
    let fake = ready.parent().unwrap();
    assert_eq!(env::var_os("PATH").unwrap(), fake.as_os_str());
    assert!(fake.join("parec").is_file() && fake.join("pactl").is_file());
    assert_eq!(
        desktop::devices(),
        vec![("mic.test-usb".into(), "Mic тестовый".into())]
    );
    let device = env::var("EV_DEVICE").unwrap();
    let wav = PathBuf::from(env::var_os("EV_WAV").unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    let controller = thread::spawn(move || {
        let start = Instant::now();
        while !ready.is_file() && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(5));
        }
        signal.store(true, Ordering::Release);
        ready.is_file()
    });
    let pcm = desktop::record(stop, &device).expect("capture failed");
    assert!(controller.join().unwrap(), "capture timed out");
    let expected = core::load(&wav).unwrap();
    assert_eq!(pcm.len(), expected.len());
    assert!(pcm == expected, "capture differs from WAV");
    let text = core::decode(&pcm, &env::var("EV_LANG").unwrap(), bridge::recognize).unwrap();
    println!("{}", text);
}
