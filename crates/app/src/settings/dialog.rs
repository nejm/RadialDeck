//! Windows' own file and folder windows. A browser never tells a page the full path of a file.

use std::path::Path;

use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Result, w};

use crate::input::hooks::send_empty_input;

#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Folder,
    Program,
    Picture,
}

/// Waits for a choice, starting from a folder or a file. `None` if the user cancels.
pub fn show(pick: Pick, start: &Path) -> Result<Option<String>> {
    // SAFETY: paired with CoUninitialize below, on the same thread.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let result = choose(pick, start);
    if com.is_ok() {
        // SAFETY: balances the call above; every interface was released by `choose`.
        unsafe { CoUninitialize() };
    }
    match result {
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
        result => result.map(Some),
    }
}

fn choose(pick: Pick, start: &Path) -> Result<String> {
    // SAFETY: COM is initialized on this thread. Strings are static or outlive the calls, and
    // the returned one is freed once.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        match pick {
            Pick::Folder => {
                options |= FOS_PICKFOLDERS;
                dialog.SetTitle(w!("Choose a folder"))?;
            }
            Pick::Program => {
                dialog.SetTitle(w!("Choose a program"))?;
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("Programs"),
                    pszSpec: w!("*.exe;*.lnk"),
                }])?;
            }
            Pick::Picture => {
                dialog.SetTitle(w!("Choose an icon"))?;
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("Pictures and programs"),
                    pszSpec: w!("*.ico;*.png;*.exe"),
                }])?;
            }
        }
        dialog.SetOptions(options)?;
        let folder = if start.is_dir() {
            Some(start)
        } else {
            start.parent().filter(|parent| parent.is_dir())
        };
        if let Some(folder) = folder {
            let folder: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(folder.as_os_str()), None)?;
            dialog.SetFolder(&folder)?;
        }
        // Lets the window open in front of the browser.
        send_empty_input();
        dialog.Show(None)?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = String::from_utf16_lossy(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(text)
    }
}
