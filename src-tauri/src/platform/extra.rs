//! Clipboard, process memory and starting the frame-time tracer.

use std::path::Path;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, POINT};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{ShellExecuteExW, DROPFILES, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// Puts the file itself on the clipboard, so Ctrl+V attaches it in Discord or Explorer.
pub fn copy_file(path: &Path) -> Result<(), String> {
    const CF_HDROP: u32 = 15;
    // A list of paths, each ended by a zero, with one more zero after the last.
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().replace('/', "\\").encode_utf16().chain([0, 0]).collect();
    let header = size_of::<DROPFILES>();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, header + wide.len() * 2).map_err(|e| e.to_string())?;
        let at = GlobalLock(memory) as *mut u8;
        if at.is_null() {
            return Err("The clipboard is out of memory".into());
        }
        std::ptr::write_unaligned(at as *mut DROPFILES, DROPFILES { pFiles: header as u32, pt: POINT::default(), fNC: false.into(), fWide: true.into() });
        std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), at.add(header), wide.len() * 2);
        let _ = GlobalUnlock(memory);
        OpenClipboard(None::<HWND>).map_err(|_| "Another program is holding the clipboard".to_string())?;
        // The clipboard owns the memory once it accepts it.
        let done = EmptyClipboard().and_then(|()| SetClipboardData(CF_HDROP, Some(HANDLE(memory.0))).map(|_| ()));
        let _ = CloseClipboard();
        done.map_err(|e| e.to_string())
    }
}

/// Memory a process has in RAM, in megabytes.
pub fn memory_mb(pid: u32) -> u64 {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        let got = GetProcessMemoryInfo(process, &mut counters, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        let _ = CloseHandle(process);
        if got.is_ok() { counters.WorkingSetSize as u64 / (1024 * 1024) } else { 0 }
    }
}

/// Runs a program as administrator (Windows asks first) and returns once it is running.
/// The returned closure waits for it to finish.
pub fn start_elevated(program: &Path, arguments: &str) -> Result<Box<dyn FnOnce() + Send>, String> {
    let file = HSTRING::from(program.as_os_str());
    let arguments = HSTRING::from(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info).map_err(|_| "The benchmark needs administrator permission to read frame times".to_string())? };
    let process = info.hProcess.0 as isize;
    Ok(Box::new(move || unsafe {
        let process = HANDLE(process as *mut _);
        WaitForSingleObject(process, 180_000);
        let _ = CloseHandle(process);
    }))
}

/// Gigabytes still free on the drive holding a folder.
pub fn free_space_gb(folder: &Path) -> Option<u64> {
    let folder = HSTRING::from(folder.as_os_str());
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(PCWSTR(folder.as_ptr()), Some(&mut free), None, None).ok()? };
    Some(free >> 30)
}
