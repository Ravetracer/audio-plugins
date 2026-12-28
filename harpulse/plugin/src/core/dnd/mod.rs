//! Dragging a file out of the window. The toolkit has no drag source, so each
//! system's own way is taken here. The button is down when a drag starts; if
//! anything goes wrong the drag simply ends.

#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod system;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;

pub use system::start;
