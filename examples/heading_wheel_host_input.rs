#[cfg(any(test, windows))]
#[path = "host_input/dpi_gate.rs"]
mod dpi_gate;
#[cfg(windows)]
#[path = "host_input/fixed.rs"]
mod fixed;
#[cfg(any(test, windows))]
#[path = "host_input/gate.rs"]
mod gate;
#[cfg(windows)]
#[path = "host_input/native.rs"]
mod native;
fn main() {
    #[cfg(windows)]
    if let Err(err) = native::run() {
        eprintln!("diagnostic-incomplete: {err}");
        std::process::exit(2);
    }
    #[cfg(not(windows))]
    {
        eprintln!("unsupported: requires native Windows WebView2 Runtime >= 138.0.3351.48");
        std::process::exit(2);
    }
}
