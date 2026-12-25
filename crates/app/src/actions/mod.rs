//! Runs actions on their own thread, so a slow launch never freezes the wheel.

pub mod browser;
mod focus;
mod folder;
mod program;
pub mod system;
mod terminal;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

use radialdeck_core::config::{Action, Item};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use crate::input::hooks::{is_down, send_empty_input};
use crate::tray::Notifier;

pub enum Job {
    Run(Item),
    /// Open a file in the user's editor.
    Edit(PathBuf),
    /// Open the settings page, at this address, in the user's browser.
    Settings(String),
}

pub fn start(notifier: Notifier) -> (Sender<Job>, JoinHandle<()>) {
    let (sender, receiver) = channel();
    let handle = std::thread::Builder::new()
        .name("actions".into())
        .spawn(move || run(&receiver, notifier))
        .expect("cannot start the action thread");
    (sender, handle)
}

fn run(jobs: &Receiver<Job>, notifier: Notifier) {
    // SAFETY: paired with CoUninitialize below, on the same thread.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    for job in jobs {
        wait_for_modifiers();
        allow_foreground();
        let (label, result) = match &job {
            Job::Run(item) => (item.label.as_str(), run_action(&item.action)),
            Job::Edit(path) => ("Edit config file", edit(path)),
            Job::Settings(url) => ("Settings", system::shell_open(url, "", None)),
        };
        if let Err(reason) = result {
            notifier.error(label, &reason);
        }
    }
    if com.is_ok() {
        // SAFETY: balances the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
}

fn run_action(action: &Action) -> Result<(), String> {
    match action {
        Action::Folder(folder) => folder::run(folder),
        Action::Browser(browser) => browser::run(browser),
        Action::Program(program) => program::run(program),
        Action::Terminal(terminal) => terminal::run(terminal),
    }
}

/// Uses the program associated with the file type, or Notepad if there is none.
pub fn edit(path: &Path) -> Result<(), String> {
    system::shell_open(&path.to_string_lossy(), "", None)
        .or_else(|_| system::launch(Path::new("notepad.exe"), &[path], None))
}

/// The launched app must not receive the chord's modifiers. Gives up after 300 ms.
fn wait_for_modifiers() {
    let deadline = Instant::now() + Duration::from_millis(300);
    while Instant::now() < deadline
        && [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .into_iter()
            .any(is_down)
    {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Lets what we launch open in front: Windows only accepts it from the process that sent the
/// last input, and the hooks kept the real input from everyone.
fn allow_foreground() {
    send_empty_input();
    // SAFETY: no pointers involved. A refusal only means the window may open behind.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}
