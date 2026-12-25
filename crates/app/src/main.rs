#![windows_subsystem = "windows"]

//! RadialDeck: hold a shortcut or a side button, move toward an item, release to run it.
//!
//! Options: `--quit` stops the running instance, `--config <file>` reads another config,
//! `--diag` logs open and draw times, `--hardware` renders on the GPU instead of WARP.

mod actions;
mod app;
mod config_file;
mod config_watch;
mod images;
mod input;
mod log;
mod overlay;
mod render;
mod settings;
mod startup;
mod themes;
mod tray;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use std::path::PathBuf;

/// Messages posted to the window, by the other threads or by the tray icon.
mod messages {
    use windows::Win32::UI::WindowsAndMessaging::WM_APP;

    pub const WHEEL_OPEN: u32 = WM_APP + 1;
    pub const WHEEL_POINTER: u32 = WM_APP + 2;
    pub const WHEEL_COMMIT: u32 = WM_APP + 3;
    pub const WHEEL_CANCEL: u32 = WM_APP + 4;
    /// A side button was only tapped. `lparam` is the button.
    pub const REPLAY_CLICK: u32 = WM_APP + 5;
    pub const TRAY: u32 = WM_APP + 6;
    pub const CONFIG_CHANGED: u32 = WM_APP + 7;
    pub const IMAGES_READY: u32 = WM_APP + 8;
}

pub struct Options {
    config: Option<PathBuf>,
    diagnostics: bool,
    warp: bool,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|arg| arg == name);
    if has("--quit") {
        quit_running_instance();
        return;
    }
    let options = Options {
        config: args
            .iter()
            .position(|arg| arg == "--config")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from),
        diagnostics: has("--diag"),
        warp: !has("--hardware"),
    };

    let Some(_instance) = SingleInstance::acquire() else {
        return;
    };
    log::init();
    std::panic::set_hook(Box::new(|info| log::write(&format!("panic: {info}"))));
    log::write("started");
    match run(options) {
        Ok(()) => log::write("stopped"),
        Err(error) => log::write(&format!("error: fatal: {error}")),
    }
}

fn run(options: Options) -> Result<()> {
    let worker = app::start(options)?;

    let mut msg = MSG::default();
    // SAFETY: standard message loop with a valid MSG.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    app::shut_down();
    let _ = worker.join();
    Ok(())
}

fn quit_running_instance() {
    // SAFETY: valid class name; posting carries no pointers.
    unsafe {
        if let Ok(hwnd) = FindWindowW(app::CLASS, None) {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

struct SingleInstance(HANDLE);

impl SingleInstance {
    fn acquire() -> Option<Self> {
        // SAFETY: valid name; the last error is read right after the call that sets it.
        unsafe {
            let mutex =
                Self(CreateMutexW(None, false, w!("Local\\RadialDeck.SingleInstance")).ok()?);
            (GetLastError() != ERROR_ALREADY_EXISTS).then_some(mutex)
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
