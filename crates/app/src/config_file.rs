//! Reads the config file, and creates it on first run.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use radialdeck_core::config::{self, Config, ConfigError};

use serde_json::Value;

use crate::actions::browser;
use crate::actions::system::readable;

pub struct ConfigFile {
    path: PathBuf,
    /// Last content seen, valid or not. Editors often write a file several times per save.
    text: Option<String>,
}

pub enum Reading {
    Unchanged,
    Loaded(Box<Config>),
    /// Refused, with the reason and its location.
    Invalid(String),
    /// Missing or locked, as happens while an editor saves.
    Unavailable(Error),
}

impl ConfigFile {
    pub fn new(path: Option<PathBuf>) -> Self {
        let path = path.unwrap_or_else(|| {
            let base = std::env::var_os("APPDATA").unwrap_or_default();
            Path::new(&base).join("RadialDeck").join("config.json")
        });
        Self { path, text: None }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn folder(&self) -> &Path {
        match self.path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        }
    }

    /// Writes the first config, with the browser profiles found. Never replaces a file.
    pub fn create_if_missing(&self) -> Result<bool, Error> {
        if self.path.try_exists()? {
            return Ok(false);
        }
        std::fs::create_dir_all(self.folder())?;
        let text = config::first_run(&browser::installed_profiles());
        replace(&self.path, &text)?;
        Ok(true)
    }

    /// Changes one top-level value and nothing else.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) -> Result<(), String> {
        let text = std::fs::read_to_string(&self.path).map_err(|error| readable(&error))?;
        let changed = config::set_value(&text, key, value).map_err(|error| error.to_string())?;
        // The file may be a link, for example into a dotfiles folder: replace what it points to.
        let target = self.path.canonicalize().map_err(|error| readable(&error))?;
        replace(&target, &changed).map_err(|error| readable(&error))?;
        // Our own write needs no reload, unless it also carries changes not read yet.
        if self.text.as_ref() == Some(&text) {
            self.text = Some(changed);
        }
        Ok(())
    }

    pub fn read(&mut self) -> Reading {
        let text = match std::fs::read(&self.path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => text,
                Err(error) => {
                    let text = String::from_utf8_lossy(error.as_bytes()).into_owned();
                    if self.text.replace(text.clone()) == Some(text) {
                        return Reading::Unchanged;
                    }
                    return Reading::Invalid("the file is not saved as UTF-8".into());
                }
            },
            Err(error) => return Reading::Unavailable(error),
        };
        if self.text.as_ref() == Some(&text) {
            return Reading::Unchanged;
        }
        let parsed = config::parse(&text);
        self.text = Some(text);
        match parsed {
            Ok(config) => Reading::Loaded(Box::new(config)),
            Err(error) => Reading::Invalid(error.to_string()),
        }
    }
}

pub enum SaveError {
    /// The file is no longer the one the changes were made from.
    Changed,
    Refused(ConfigError),
    Io(String),
}

/// Replaces the whole file with a valid config, if it still holds `base`.
pub fn save(path: &Path, base: Option<&str>, text: &str) -> Result<(), SaveError> {
    config::parse(text).map_err(SaveError::Refused)?;
    if let Some(base) = base
        && std::fs::read_to_string(path)? != base
    {
        return Err(SaveError::Changed);
    }
    // As in `set`, follow a link.
    replace(&path.canonicalize()?, text)?;
    Ok(())
}

impl From<Error> for SaveError {
    fn from(error: Error) -> Self {
        Self::Io(readable(&error))
    }
}

/// Written aside first, so a crash cannot leave half a file.
fn replace(path: &Path, text: &str) -> Result<(), Error> {
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

/// The config used when there is no valid file at startup.
pub fn built_in() -> Config {
    config::parse(&config::first_run(&[])).unwrap_or_default()
}

/// Worth another try: the file may be in the middle of being saved.
pub fn is_temporary(error: &Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::PermissionDenied
    ) || matches!(
        error.raw_os_error(),
        Some(SHARING_VIOLATION | LOCK_VIOLATION)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_then_follow_changes() {
        let folder = std::env::temp_dir().join(format!("radialdeck-test-{}", std::process::id()));
        let mut file = ConfigFile::new(Some(folder.join("é").join("config.json")));
        assert!(matches!(file.read(), Reading::Unavailable(_)));
        assert!(file.create_if_missing().unwrap());
        assert!(!file.create_if_missing().unwrap());
        assert!(matches!(file.read(), Reading::Loaded(_)));
        assert!(matches!(file.read(), Reading::Unchanged));

        file.set("theme", "glass").unwrap();
        assert!(matches!(file.read(), Reading::Unchanged), "own write");
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert!(text.contains(r#""theme": "glass""#));
        std::fs::write(file.path(), text.replace("Folders", "Dossiers")).unwrap();
        file.set("theme", "segments").unwrap();
        assert!(matches!(file.read(), Reading::Loaded(_)), "unread edit");

        std::fs::write(file.path(), "{ oops").unwrap();
        assert!(file.set("theme", "glass").is_err());
        assert!(matches!(file.read(), Reading::Invalid(_)));
        assert!(matches!(file.read(), Reading::Unchanged));
        assert!(!file.create_if_missing().unwrap(), "never replaces a file");

        std::fs::write(file.path(), [b'{', 0xE9, b'}']).unwrap();
        assert!(matches!(file.read(), Reading::Invalid(m) if m.contains("UTF-8")));
        std::fs::write(file.path(), "{}").unwrap();
        assert!(matches!(file.read(), Reading::Loaded(_)));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
