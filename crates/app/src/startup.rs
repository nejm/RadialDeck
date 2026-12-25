//! "Start with Windows": one value under the user's `Run` key.

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::actions::system::{quote, readable};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where Windows keeps the choices made in Task Manager and in Settings.
const APPROVED: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("RadialDeck");

/// Follows the config. When off, only an entry for this very program is removed, so that a
/// second copy does not undo the choice made in the first.
pub fn follow(enabled: bool, config: Option<&Path>) -> Result<(), String> {
    let command = command(config)?;
    let is_ours = registered().as_ref() == Some(&command);
    match (enabled, is_ours) {
        (true, false) => write(&command),
        (false, true) => remove(),
        _ => Ok(()),
    }
}

/// Follows a choice made in the tray menu.
pub fn set(enabled: bool, config: Option<&Path>) -> Result<(), String> {
    if enabled {
        write(&command(config)?)
    } else {
        remove()
    }
}

/// Whether the user turned the entry off in Task Manager, which Windows puts first.
pub fn is_blocked() -> bool {
    let mut state = [0u8; 12];
    let mut size = state.len() as u32;
    // SAFETY: the buffer is valid and its size is given.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED,
            NAME,
            RRF_RT_REG_BINARY,
            None,
            Some(state.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    // Odd means disabled.
    result.is_ok() && state[0] & 1 == 1
}

/// Starts this exe again, with the same config.
fn command(config: Option<&Path>) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|error| readable(&error))?;
    let mut command = format!("\"{}\"", exe.display());
    if let Some(config) = config {
        let config = std::path::absolute(config).map_err(|error| readable(&error))?;
        command += &format!(" --config {}", quote(&config.to_string_lossy()));
    }
    Ok(command)
}

fn registered() -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: the buffer is valid and its size is given in bytes.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    // The size includes the terminator.
    let length = (size as usize / 2).checked_sub(1)?;
    result
        .is_ok()
        .then(|| String::from_utf16_lossy(&buffer[..length]))
}

fn write(command: &str) -> Result<(), String> {
    let text: Vec<u16> = HSTRING::from(command).iter().copied().chain([0]).collect();
    // SAFETY: the data is a terminated string and its size is given in bytes.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            REG_SZ.0,
            Some(text.as_ptr().cast()),
            size_of_val(text.as_slice()) as u32,
        )
    })
}

fn remove() -> Result<(), String> {
    // SAFETY: valid strings.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => check(result),
    }
}

fn check(result: WIN32_ERROR) -> Result<(), String> {
    result.ok().map_err(|error| error.message())
}
