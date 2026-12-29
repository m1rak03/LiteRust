//! Standalone #24 feasibility fixture. Not compiled into LiteRust's product.
//! The driving input must arrive via Tao's real OS DeviceEvent, not a page IPC,
//! CDP input call, subclass hook, or a signal from the external test driver.

#[cfg(all(windows, feature = "desktop"))]
#[path = "heading_wheel/model.rs"]
mod model;
#[cfg(all(windows, feature = "desktop"))]
#[path = "heading_wheel/native.rs"]
mod native;

#[cfg(all(windows, feature = "desktop"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::run()
}
#[cfg(not(all(windows, feature = "desktop")))]
fn main() {
    eprintln!("This feasibility probe requires Windows WebView2 desktop.");
    std::process::exit(1);
}
