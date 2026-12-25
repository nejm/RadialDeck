//! The tray icon, its menu and its notifications.

use radialdeck_core::config::Theme;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result};

use crate::input::hooks::send_empty_input;
use crate::{log, messages};

const ICON_ID: u32 = 1;
/// The icon's number in assets/app.rc.
const ICON_RESOURCE: PCWSTR = PCWSTR(std::ptr::without_provenance(1));

/// Shows the icon while alive.
pub struct Tray {
    window: HWND,
    icon: HICON,
}

#[derive(Clone, Copy)]
pub enum Command {
    SetTheme(Theme),
    Settings,
    EditConfig,
    Pause,
    StartWithWindows,
    Quit,
}

impl Tray {
    pub fn add(window: HWND) -> Self {
        let icon = load_icon().unwrap_or_else(|error| {
            log::write(&format!("error: no tray icon image: {error}"));
            HICON::default()
        });
        let tray = Self { window, icon };
        tray.restore(false);
        tray
    }

    /// Adds the icon, at startup and each time Explorer restarts.
    pub fn restore(&self, paused: bool) {
        let mut data = self.described(paused);
        // Explorer may not be ready at logon. It asks for the icons again once it is.
        if !send(NIM_ADD, &data) {
            log::write("error: cannot add the tray icon");
            return;
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        send(NIM_SETVERSION, &data);
    }

    pub fn set_paused(&self, paused: bool) {
        send(NIM_MODIFY, &self.described(paused));
    }

    fn described(&self, paused: bool) -> NOTIFYICONDATAW {
        let mut data = data(self.window);
        data.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_MESSAGE;
        data.uCallbackMessage = messages::TRAY;
        data.hIcon = self.icon;
        let tip = if paused {
            "RadialDeck (paused)"
        } else {
            "RadialDeck"
        };
        copy(&mut data.szTip, tip);
        data
    }

    pub fn notifier(&self) -> Notifier {
        Notifier {
            window: self.window.0 as usize,
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        send(NIM_DELETE, &data(self.window));
        // SAFETY: loaded without LR_SHARED, and released once.
        let _ = unsafe { DestroyIcon(self.icon) };
    }
}

fn load_icon() -> Result<HICON> {
    // SAFETY: the resource is in this exe.
    unsafe {
        let icon = LoadImageW(
            Some(GetModuleHandleW(None)?.into()),
            ICON_RESOURCE,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )?;
        Ok(HICON(icon.0))
    }
}

/// Where to open the menu, if this tray message asks for it (left or right click, keyboard).
pub fn menu_requested(wparam: WPARAM, lparam: LPARAM) -> Option<(i32, i32)> {
    const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
    let event = lparam.0 as u32 & 0xFFFF;
    // Version 4 icons send signed 16-bit screen coordinates.
    let at = (
        i32::from(wparam.0 as u16 as i16),
        i32::from((wparam.0 >> 16) as u16 as i16),
    );
    matches!(event, WM_CONTEXTMENU | NIN_SELECT | NIN_KEYSELECT).then_some(at)
}

/// What the menu shows as checked.
pub struct Checked {
    pub theme: Theme,
    pub paused: bool,
    pub start_with_windows: bool,
}

/// Shows the menu and waits for a choice.
pub fn show_menu(window: HWND, at: (i32, i32), checked: &Checked) -> Option<Command> {
    // Menu ids are positions in this list, plus one.
    let mut commands = Vec::new();
    let mut add = |menu: &Menu, label: &str, checked: bool, command: Command| {
        commands.push(command);
        menu.add(label, checked, commands.len())
    };
    let themes = Menu::new().ok()?;
    let menu = Menu::new().ok()?;
    add(&menu, "Settings", false, Command::Settings).ok()?;
    for choice in Theme::ALL {
        add(
            &themes,
            choice.name(),
            choice == checked.theme,
            Command::SetTheme(choice),
        )
        .ok()?;
    }
    menu.add_submenu("Theme", themes).ok()?;
    add(&menu, "Edit config file", false, Command::EditConfig).ok()?;
    add(&menu, "Pause RadialDeck", checked.paused, Command::Pause).ok()?;
    add(
        &menu,
        "Start with Windows",
        checked.start_with_windows,
        Command::StartWithWindows,
    )
    .ok()?;
    menu.add_separator().ok()?;
    add(&menu, "Quit", false, Command::Quit).ok()?;

    let chosen = menu.track(window, at)?;
    commands.get(chosen - 1).copied()
}

struct Menu(HMENU);

impl Menu {
    fn new() -> Result<Self> {
        // SAFETY: no arguments.
        unsafe { CreatePopupMenu() }.map(Self)
    }

    fn add(&self, label: &str, checked: bool, id: usize) -> Result<()> {
        let checked = if checked { MF_CHECKED } else { MF_UNCHECKED };
        // SAFETY: a live menu; Windows copies the text.
        unsafe { AppendMenuW(self.0, MF_STRING | checked, id, &HSTRING::from(label)) }
    }

    fn add_separator(&self) -> Result<()> {
        // SAFETY: a live menu.
        unsafe { AppendMenuW(self.0, MF_SEPARATOR, 0, None) }
    }

    fn add_submenu(&self, label: &str, submenu: Self) -> Result<()> {
        // SAFETY: two live menus. On success the submenu belongs to this one.
        unsafe {
            AppendMenuW(
                self.0,
                MF_POPUP,
                submenu.0.0 as usize,
                &HSTRING::from(label),
            )?;
        }
        std::mem::forget(submenu);
        Ok(())
    }

    /// Returns the id of the chosen item.
    fn track(&self, window: HWND, at: (i32, i32)) -> Option<usize> {
        // Without the foreground, a click elsewhere would not close the menu. Windows can
        // refuse it unless this process sent the last input.
        send_empty_input();
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        // SAFETY: a live menu and our own window.
        let chosen = unsafe {
            let _ = SetForegroundWindow(window);
            TrackPopupMenu(self.0, flags, at.0, at.1, None, window, None)
        };
        usize::try_from(chosen.0).ok().filter(|&id| id > 0)
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: created by us and destroyed once, with its submenus.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

/// Shows notifications from any thread.
#[derive(Clone, Copy)]
pub struct Notifier {
    window: usize,
}

impl Notifier {
    pub fn error(self, title: &str, reason: &str) {
        log::write(&format!("error: {title}: {reason}"));
        let mut data = data(HWND(self.window as *mut _));
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_WARNING;
        copy(&mut data.szInfoTitle, title);
        copy(&mut data.szInfo, reason);
        if !send(NIM_MODIFY, &data) {
            log::write("error: the notification could not be shown");
        }
    }
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn send(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: cbSize is set and the struct outlives the call.
    unsafe { Shell_NotifyIconW(message, data) }.as_bool()
}

/// Copies text into a fixed, zeroed buffer. Cuts between characters and keeps the terminator.
fn copy(buffer: &mut [u16], text: &str) {
    let mut end = 0;
    for c in text.chars() {
        if end + c.len_utf16() >= buffer.len() {
            break;
        }
        end += c.encode_utf16(&mut buffer[end..]).len();
    }
}

#[cfg(test)]
mod tests {
    use super::copy;

    #[test]
    fn long_text_is_cut_between_characters() {
        let mut buffer = [0u16; 4];
        copy(&mut buffer, "ab😀");
        assert_eq!(String::from_utf16_lossy(&buffer), "ab\0\0");
        let mut buffer = [0u16; 5];
        copy(&mut buffer, "ab😀cd");
        assert_eq!(String::from_utf16_lossy(&buffer), "ab😀\0");
    }
}
