//! Machine memory queries for sizing work to the host.

/// Returns the physical memory that is free now, in bytes, or `None` when the query fails.
///
/// It moves with whatever else is running, such as the game that waits for the distant land, so two
/// runs on one machine can differ. Use it only for choices that do not change the output.
pub fn free_physical_memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` is a writable `MEMORYSTATUSEX` with `dwLength` set, as the API requires.
    let filled = unsafe { GlobalMemoryStatusEx(&mut status) };
    (filled != 0).then_some(status.ullAvailPhys)
}
