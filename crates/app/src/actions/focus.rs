use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

use crate::input::hooks::send_empty_input;

pub fn bring_to_front(hwnd: HWND) -> Result<(), String> {
    // SAFETY: a stale window handle only makes these calls fail.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            // Async: a hung program must not block the action thread.
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        if set_foreground(hwnd) {
            return Ok(());
        }
    }
    send_empty_input();
    if set_foreground(hwnd) {
        return Ok(());
    }
    Err("Windows refused to bring the window to the front".into())
}

/// The return value of SetForegroundWindow is not reliable, so check the actual result.
fn set_foreground(hwnd: HWND) -> bool {
    // SAFETY: no pointers involved.
    let _ = unsafe { SetForegroundWindow(hwnd) };
    for _ in 0..10 {
        // SAFETY: no pointers involved.
        if unsafe { GetForegroundWindow() } == hwnd {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

struct Search<F> {
    matches: F,
    found: Option<HWND>,
}

/// First match in z-order among visible, non-cloaked, unowned top-level windows.
pub fn find_window<F: Fn(&Path) -> bool>(matches: F) -> Option<HWND> {
    let mut search = Search {
        matches,
        found: None,
    };
    // SAFETY: EnumWindows is synchronous, so `search` outlives every callback. It reports an
    // error when the callback stops early, which is how a match ends the search.
    let _ = unsafe { EnumWindows(Some(visit::<F>), LPARAM(&raw mut search as isize)) };
    search.found
}

unsafe extern "system" fn visit<F: Fn(&Path) -> bool>(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the exclusive `Search` pointer passed by find_window.
    let search = unsafe { &mut *(lparam.0 as *mut Search<F>) };
    if is_app_window(hwnd)
        && process_path(hwnd).is_some_and(|path| (search.matches)(Path::new(&path)))
    {
        search.found = Some(hwnd);
        return BOOL(0);
    }
    BOOL(1)
}

fn is_app_window(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: DWMWA_CLOAKED writes one u32.
    unsafe {
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        IsWindowVisible(hwnd).as_bool()
            && cloaked == 0
            && GetWindow(hwnd, GW_OWNER).map_or(true, |owner| owner.is_invalid())
    }
}

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcess and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn process_path(hwnd: HWND) -> Option<String> {
    let mut id = 0;
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: valid out pointers, and `length` is the buffer's capacity.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut id));
        let process = Process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?);
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
        .ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}
