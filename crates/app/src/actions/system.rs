//! Small wrappers around the Windows calls shared by the actions.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED};
use windows::Win32::Storage::FileSystem::SearchPathW;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

/// Replaces `%NAME%` with environment variables. Unknown names stay as written.
pub fn expand(text: &str) -> String {
    let source = HSTRING::from(text);
    // SAFETY: the binding passes the buffer with its length; the result is the length needed,
    // terminator included.
    unsafe {
        let length = ExpandEnvironmentStringsW(&source, None) as usize;
        let mut buffer = vec![0u16; length];
        let written = ExpandEnvironmentStringsW(&source, Some(&mut buffer)) as usize;
        if written == 0 || written > length {
            return text.to_owned();
        }
        String::from_utf16_lossy(&buffer[..written - 1])
    }
}

/// Finds an exe the way Windows does, through PATH.
pub fn find_on_path(exe: &str) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    // SAFETY: the binding passes the buffer with its length.
    let length = unsafe {
        SearchPathW(
            PCWSTR::null(),
            &HSTRING::from(exe),
            PCWSTR::null(),
            Some(&mut buffer),
            None,
        )
    } as usize;
    (length > 0 && length < buffer.len())
        .then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
}

/// Starts a program with separate arguments. Its folder is the default working directory.
pub fn launch<S: AsRef<OsStr>>(
    exe: &Path,
    args: &[S],
    directory: Option<&Path>,
) -> Result<(), String> {
    let mut command = Command::new(exe);
    command.args(args);
    let own_folder = exe.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(directory) = directory.or(own_folder) {
        command.current_dir(directory);
    }
    match command.spawn() {
        Ok(_) => Ok(()),
        Err(error) if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED.0 as i32) => {
            let args = args.iter().map(|a| quote(&a.as_ref().to_string_lossy()));
            shell_open(
                &exe.to_string_lossy(),
                &args.collect::<Vec<_>>().join(" "),
                directory.or(own_folder),
            )
        }
        Err(error) => Err(readable(&error)),
    }
}

/// Opens anything Explorer can: folders, shortcuts, packaged apps, elevated programs.
pub fn shell_open(file: &str, parameters: &str, directory: Option<&Path>) -> Result<(), String> {
    let file = HSTRING::from(file);
    let parameters = HSTRING::from(parameters);
    let directory = directory.map(|d| HSTRING::from(d.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // The action thread has no message loop, so the call must finish before it returns.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: directory
            .as_ref()
            .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: cbSize is set and every string outlives the call.
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => Ok(()),
        // The user answered No to the elevation prompt.
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => Ok(()),
        Err(error) => Err(error.message()),
    }
}

/// Quotes one argument for the few calls that only take a command line, following the rules
/// of CommandLineToArgvW.
pub fn quote(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '\n', '"']) {
        return argument.to_owned();
    }
    format!("\"{}\"", escape_quotes(argument, true))
}

/// Escapes the quotes in an argument. `enclosed` tells whether it will be put between quotes,
/// in which case trailing backslashes must not escape the closing one.
pub fn escape_quotes(argument: &str, enclosed: bool) -> String {
    let mut escaped = String::new();
    let mut backslashes = 0;
    for c in argument.chars() {
        match c {
            '\\' => backslashes += 1,
            // Backslashes before a quote are doubled, plus one for the quote itself.
            '"' => {
                escaped.extend(std::iter::repeat_n('\\', backslashes + 1));
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
        escaped.push(c);
    }
    if enclosed {
        escaped.extend(std::iter::repeat_n('\\', backslashes));
    }
    escaped
}

/// The system's message, without Rust's "(os error 2)".
pub fn readable(error: &std::io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(end) => text[..end].to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_variables() {
        let windir = std::env::var("WINDIR").unwrap();
        assert_eq!(expand(r"%WINDIR%\é a"), format!(r"{windir}\é a"));
        assert_eq!(expand(""), "");
        assert_eq!(expand("100% %NO_SUCH_VAR_1%"), "100% %NO_SUCH_VAR_1%");
    }

    #[test]
    fn quotes_arguments() {
        for (raw, quoted) in [
            ("plain", "plain"),
            (r"C:\a\", r"C:\a\"),
            ("", r#""""#),
            ("a b", r#""a b""#),
            (r"C:\a b\", r#""C:\a b\\""#),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r#"a\"b"#, r#""a\\\"b""#),
        ] {
            assert_eq!(quote(raw), quoted);
        }
    }

    #[test]
    fn searches_path() {
        assert!(find_on_path("cmd.exe").is_some());
        assert!(find_on_path("no-such-program-1.exe").is_none());
    }
}
