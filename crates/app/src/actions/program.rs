use std::path::{Path, PathBuf};

use radialdeck_core::config::{IfRunning, ProgramAction};

use super::focus;
use super::system::{expand, launch, quote, shell_open};

pub fn run(action: &ProgramAction) -> Result<(), String> {
    let path = expand(&action.path);
    let directory = action
        .working_directory
        .as_deref()
        .map(|directory| PathBuf::from(expand(directory)));
    if let Some(directory) = &directory
        && !directory.is_dir()
    {
        return Err(format!("Folder not found: {}", directory.display()));
    }

    let exe = Path::new(&path);
    if path.starts_with("shell:") || !is_executable(exe) {
        // Packaged apps, shortcuts and documents: launch only.
        let args: Vec<String> = action.args.iter().map(|arg| quote(arg)).collect();
        return shell_open(&path, &args.join(" "), directory.as_deref());
    }
    if action.if_running() == IfRunning::Focus
        && let Some(window) = focus::find_window(|running| is_same_program(exe, running))
    {
        return focus::bring_to_front(window);
    }
    launch(exe, &action.args, directory.as_deref())
}

fn is_executable(path: &Path) -> bool {
    path.extension().is_none_or(|extension| {
        ["exe", "com", "bat", "cmd"]
            .into_iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

fn is_same_program(wanted: &Path, running: &Path) -> bool {
    let same = |a: &Path, b: &Path| {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    };
    let same_name = wanted
        .file_name()
        .zip(running.file_name())
        .is_some_and(|(a, b)| {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        });
    if !same_name {
        return false;
    }
    // A bare name is looked up in PATH, so there is no path to compare.
    if wanted.components().count() == 1 || same(wanted, running) {
        return true;
    }
    // On Windows 11, System32\notepad.exe only starts the Store version, which runs from
    // WindowsApps.
    if is_inside(wanted, "WINDIR", "") && is_inside(running, "ProgramFiles", "WindowsApps") {
        return true;
    }
    // Links and junctions, such as Scoop's "current" folders.
    match (wanted.canonicalize(), running.canonicalize()) {
        (Ok(wanted), Ok(running)) => same(&wanted, &running),
        _ => false,
    }
}

fn is_inside(path: &Path, variable: &str, folder: &str) -> bool {
    let Some(base) = std::env::var_os(variable) else {
        return false;
    };
    let base = PathBuf::from(base).join(folder);
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(&base))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_running_programs() {
        let same = |a: &str, b: &str| is_same_program(Path::new(a), Path::new(b));
        assert!(same(r"C:\Apps\É.exe", r"c:\apps\é.EXE"));
        assert!(!same(r"C:\Apps\a.exe", r"C:\Other\a.exe"));
        assert!(!same(r"C:\Apps\a.exe", r"C:\Apps\b.exe"));
        assert!(same("a.exe", r"C:\Other\A.exe"));
        let store = r"C:\Program Files\WindowsApps\Microsoft.WindowsNotepad_1\Notepad\Notepad.exe";
        assert!(same(&expand(r"%WINDIR%\System32\notepad.exe"), store));
        assert!(!same(r"C:\Apps\notepad.exe", store));
    }

    #[test]
    fn executables() {
        for path in ["a.EXE", "a.cmd", r"C:\x\tool"] {
            assert!(is_executable(Path::new(path)));
        }
        for path in ["a.lnk", "a.txt", "a.msc"] {
            assert!(!is_executable(Path::new(path)));
        }
    }
}
