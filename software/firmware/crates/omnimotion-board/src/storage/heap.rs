//! The heap [`super::init_heap`] installs. The simulator reads these sizes too.

/// Room for the page cache plus one blob in flight. Applications storing
/// anything larger should install their own allocator instead of `init_heap`.
pub const DEFAULT_HEAP: usize = 96 * 1024;

/// RAM the bootloader used and hands back, which esp-radio needs for its WiFi
/// buffers on top of what NVS takes.
pub const RECLAIMED_HEAP: usize = 64 * 1024;
