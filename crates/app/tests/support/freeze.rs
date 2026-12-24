use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::Threading::{OpenThread, SuspendThread, THREAD_SUSPEND_RESUME};

/// Freezes every thread of a process, as if it had hung.
pub fn freeze(process: u32) -> usize {
    let mut frozen = 0;
    // SAFETY: every handle is checked before use and closed afterwards, and
    // `entry` has its size set as Windows requires.
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else {
            return 0;
        };
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = Thread32First(all, &mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == process
                && let Ok(thread) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
            {
                frozen += usize::from(SuspendThread(thread) != u32::MAX);
                let _ = CloseHandle(thread);
            }
            more = Thread32Next(all, &mut entry).is_ok();
        }
        let _ = CloseHandle(all);
    }
    frozen
}
