//! Lifecycle and error log. Never write keystrokes here.

use std::fs::{File, OpenOptions, create_dir_all, rename};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Win32::System::SystemInformation::GetLocalTime;

/// A full log becomes `radialdeck.old.log`, replacing the previous one.
const MAX_BYTES: u64 = 512 * 1024;

static LOG: Mutex<Option<Log>> = Mutex::new(None);

struct Log {
    path: PathBuf,
    file: File,
    size: u64,
}

impl Log {
    fn open(path: PathBuf) -> std::io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self { path, file, size })
    }

    fn write(&mut self, line: &str) -> std::io::Result<()> {
        if self.size > MAX_BYTES {
            // If another program holds the file, keep writing to it.
            let _ = rename(&self.path, self.path.with_extension("old.log"));
            *self = Self::open(self.path.clone())?;
        }
        self.file.write_all(line.as_bytes())?;
        self.size += line.len() as u64;
        Ok(())
    }
}

pub fn init() {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let folder = Path::new(&base).join("RadialDeck").join("logs");
    if create_dir_all(&folder).is_err() {
        return;
    }
    if let Ok(mut log) = LOG.lock() {
        *log = Log::open(folder.join("radialdeck.log")).ok();
    }
}

pub fn write(message: &str) {
    // SAFETY: no arguments.
    let t = unsafe { GetLocalTime() };
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {message}\n",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    );
    if let Ok(mut log) = LOG.lock()
        && let Some(log) = log.as_mut()
    {
        let _ = log.write(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_a_new_file_when_full() {
        let folder = std::env::temp_dir().join(format!("radialdeck-log-{}", std::process::id()));
        create_dir_all(&folder).unwrap();
        let path = folder.join("radialdeck.log");
        std::fs::write(&path, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        let mut log = Log::open(path.clone()).unwrap();
        log.write("one\n").unwrap();
        log.write("two\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\ntwo\n");
        let old = std::fs::metadata(folder.join("radialdeck.old.log")).unwrap();
        assert_eq!(old.len(), MAX_BYTES + 1);
        drop(log);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
