// A narrowly gated probe. No global input, hooks, recording or application startup.
fn main() -> Result<(), String> {
    use std::env;
    use std::io::{self, Write};
    if env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
        || env::var("RUNNER_OS").as_deref() != Ok("Windows")
        || env::var("EVOICE_FIELD_CI").as_deref() != Ok("disposable")
    {
        return Err("Refused: a disposable, opted-in GitHub Windows VM is required".into());
    }
    let mut args = env::args().skip(1);
    let root = HWND(
        args.next()
            .and_then(|s| s.parse().ok())
            .ok_or("missing fixture HWND")?,
    );
    let pid = args
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or("missing fixture PID")?;
    let pinned = focus()?;
    require(pinned.root == root && pinned.pid == pid, "not the fixture")?;
    let Ok(target) = capture_target() else {
        require(focus()? == pinned, "fixture lost focus during capture")?;
        println!("REFUSED");
        return Ok(());
    };
    require(
        target.focus.root == root && target.focus.pid == pid,
        "not the fixture",
    )?;
    println!("CAPTURED");
    io::stdout().flush().map_err(|_| "stdout")?;
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(|_| "stdin")?;
    require(line.trim_end() == "deliver", "cancelled")?;
    match insert_text_into(&target, "Фраза 😀 ") {
        Ok(()) => println!("VERIFIED"),
        Err(_) => println!("UNVERIFIED"),
    }
    Ok(())
}

#[allow(dead_code)]
#[path = "../../src/clipboard.rs"]
mod clipboard;

mod text_insert {
    pub(crate) use super::PasteProof;
}

include!("../../src/text_insert.rs");
