//! What the operating system says about the machine.

#[cfg(windows)]
mod windows;

/// Physical memory, in bytes.
pub fn ram_bytes() -> Option<u64> {
    #[cfg(windows)]
    return windows::ram_bytes();
    #[cfg(not(windows))]
    return None;
}

/// Memory of the largest GPU with memory of its own, in bytes. An
/// integrated GPU reports only a small reserved slice.
pub fn dedicated_vram_bytes() -> Option<u64> {
    #[cfg(windows)]
    return windows::dedicated_vram_bytes();
    #[cfg(not(windows))]
    return None;
}
