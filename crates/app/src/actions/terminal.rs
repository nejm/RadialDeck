use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use radialdeck_core::config::{Shell, TerminalAction};
use windows::Win32::System::Threading::CREATE_NEW_CONSOLE;

use super::system::{escape_quotes, expand, find_on_path, launch, readable};

pub fn run(action: &TerminalAction) -> Result<(), String> {
    let path = expand(&action.path);
    if !Path::new(&path).is_dir() {
        return Err(format!("Folder not found: {path}"));
    }
    let shell = shell_exe(action.shell());
    // Without a command or a shell, Windows Terminal opens the user's default profile.
    let needs_shell = action.shell.is_some() || action.command.is_some();
    if needs_shell && find_on_path(shell).is_none() {
        return Err(format!("{shell} is not installed"));
    }

    if let Some(wt) = find_on_path("wt.exe") {
        let args = wt_args(
            &path,
            needs_shell.then_some(shell),
            action.command.as_deref(),
        );
        return launch(&wt, &args, None);
    }
    Command::new(shell)
        .args(shell_args(action.command.as_deref()))
        .current_dir(&path)
        .creation_flags(CREATE_NEW_CONSOLE.0)
        .spawn()
        .map(drop)
        .map_err(|error| readable(&error))
}

fn shell_exe(shell: Shell) -> &'static str {
    match shell {
        Shell::Pwsh => "pwsh.exe",
        Shell::Powershell => "powershell.exe",
    }
}

fn shell_args(command: Option<&str>) -> Vec<String> {
    match command {
        Some(command) => ["-NoExit", "-Command", command].map(str::to_owned).into(),
        None => Vec::new(),
    }
}

fn wt_args(path: &str, shell: Option<&str>, command: Option<&str>) -> Vec<String> {
    let mut args = vec!["-d".to_owned(), trim_backslash(path).to_owned()];
    if let Some(shell) = shell {
        args.push(shell.to_owned());
        // wt puts arguments that contain spaces between quotes again when it starts the shell,
        // but leaves the quotes inside them unescaped.
        let args_for_wt = |arg: String| escape_quotes(&arg, arg.contains(' '));
        args.extend(shell_args(command).into_iter().map(args_for_wt));
    }
    // `;` separates commands for wt.
    args.iter().map(|arg| arg.replace(';', r"\;")).collect()
}

/// Removes trailing backslashes, except from a drive root, where `C:` means something else.
fn trim_backslash(path: &str) -> &str {
    let trimmed = path.trim_end_matches('\\');
    if trimmed.ends_with(':') && trimmed.len() < path.len() {
        &path[..=trimmed.len()]
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_backslash() {
        for (path, expected) in [
            (r"C:\a b\", r"C:\a b"),
            (r"C:\a", r"C:\a"),
            (r"C:\", r"C:\"),
            (r"C:\\", r"C:\"),
            (r"\\server\share\", r"\\server\share"),
        ] {
            assert_eq!(trim_backslash(path), expected);
        }
    }

    #[test]
    fn windows_terminal_arguments() {
        assert_eq!(wt_args(r"C:\é b\", None, None), ["-d", r"C:\é b"]);
        assert_eq!(
            wt_args(r"C:\a;b", Some("powershell.exe"), Some("cd ..; ls")),
            [
                "-d",
                r"C:\a\;b",
                "powershell.exe",
                "-NoExit",
                "-Command",
                r"cd ..\; ls"
            ]
        );
        let command = |text| wt_args("C:\\", Some("pwsh.exe"), Some(text)).pop().unwrap();
        assert_eq!(command(r#"echo "a b""#), r#"echo \"a b\""#);
        assert_eq!(command(r"cd C:\"), r"cd C:\\");
        assert_eq!(command(r"C:\"), r"C:\");
        assert_eq!(
            wt_args("C:\\", Some("pwsh.exe"), None),
            ["-d", "C:\\", "pwsh.exe"]
        );
    }
}
