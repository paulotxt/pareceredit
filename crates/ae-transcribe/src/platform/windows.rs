use std::mem::size_of;

use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

pub fn ram_bytes() -> Option<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` is a valid MEMORYSTATUSEX with its length set, as the
    // function requires, and lives for the whole call.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(status.ullTotalPhys)
}

pub fn dedicated_vram_bytes() -> Option<u64> {
    // SAFETY: plain COM calls on objects owned by the `windows` wrappers,
    // which release them when dropped.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut largest: Option<u64> = None;
    for index in 0u32.. {
        // SAFETY: as above; the enumeration ends with an error.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        // SAFETY: as above.
        let Ok(description) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        // The software rasterizer is not a GPU.
        if description.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let memory = description.DedicatedVideoMemory as u64;
        largest = Some(largest.map_or(memory, |best| best.max(memory)));
    }
    largest
}
