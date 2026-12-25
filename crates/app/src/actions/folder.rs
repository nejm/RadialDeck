use std::path::Path;

use radialdeck_core::config::FolderAction;

use super::system::{expand, shell_open};

pub fn run(action: &FolderAction) -> Result<(), String> {
    let mut path = expand(&action.path);
    // Virtual folders such as shell:Downloads are not on disk.
    if !path.starts_with("shell:") && !path.starts_with("::") {
        if !Path::new(&path).is_dir() {
            return Err(format!("Folder not found: {path}"));
        }
        // Without it, "C:\Tools" could run a "C:\Tools.exe" next to the folder.
        if !path.ends_with(['\\', '/']) {
            path.push('\\');
        }
    }
    shell_open(&path, "", None)
}
