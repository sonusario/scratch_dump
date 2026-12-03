//! payload.rs
//!
//! A small, genuinely portable program to compile and sign. It reads its own
//! config from next to the executable (falling back to an embedded default),
//! so it has no fixed install path and ships as a single file.
//!
//! Build portably (see examples/config.toml for the static-CRT setup):
//!
//!     cargo build --release
//!     # target/release/payload.exe -- no runtime DLLs needed
//!
//! Then sign it with examples/sign.ps1.

use std::io::Read;

// Embedded fallback so the exe works even with no sidecar file present.
const DEFAULT_GREETING: &str = "Hello from a portable, self-signed Rust exe!";

fn main() {
    let greeting = load_sidecar_greeting().unwrap_or_else(|| DEFAULT_GREETING.to_string());
    println!("{greeting}");
    println!("Running from: {}", current_dir_display());
}

/// Looks for `greeting.txt` next to the executable and returns its contents.
fn load_sidecar_greeting() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join("greeting.txt");
    let mut s = String::new();
    std::fs::File::open(path).ok()?.read_to_string(&mut s).ok()?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn current_dir_display() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.display().to_string()))
        .unwrap_or_else(|| ".".to_string())
}
