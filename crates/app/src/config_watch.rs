//! Tells the UI thread when something changes in the config folder.

use std::path::Path;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, Result};

use crate::messages;

/// Watches while alive.
pub struct ConfigWatch {
    stop: HANDLE,
    thread: Option<JoinHandle<()>>,
}

impl ConfigWatch {
    pub fn start(folder: &Path, window: HWND) -> Result<Self> {
        // SAFETY: valid string; both handles are released in `drop`, after the thread ended,
        // or by the thread itself.
        let (stop, changes) = unsafe {
            let changes = FindFirstChangeNotificationW(
                &HSTRING::from(folder.as_os_str()),
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_LAST_WRITE,
            )?;
            (CreateEventW(None, true, false, None)?, changes)
        };
        let raw = (stop.0 as usize, changes.0 as usize, window.0 as usize);
        let thread = std::thread::Builder::new()
            .name("config".into())
            .spawn(move || {
                watch(
                    HANDLE(raw.0 as *mut _),
                    HANDLE(raw.1 as *mut _),
                    HWND(raw.2 as *mut _),
                );
            })
            .expect("cannot start the config thread");
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for ConfigWatch {
    fn drop(&mut self) {
        // SAFETY: the thread uses `stop` until it ends, so it is closed after the join.
        unsafe {
            let _ = SetEvent(self.stop);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            let _ = CloseHandle(self.stop);
        }
    }
}

fn watch(stop: HANDLE, changes: HANDLE, window: HWND) {
    // SAFETY: both handles stay valid for the whole loop; `changes` is owned by this thread.
    unsafe {
        while WaitForMultipleObjects(&[stop, changes], false, INFINITE).0 == WAIT_OBJECT_0.0 + 1 {
            let _ = PostMessageW(Some(window), messages::CONFIG_CHANGED, WPARAM(0), LPARAM(0));
            if FindNextChangeNotification(changes).is_err() {
                break;
            }
        }
        let _ = FindCloseChangeNotification(changes);
    }
}
