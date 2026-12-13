//! A JSON file that the server and any number of CLI runs share. Every
//! change locks it, reads it, changes it and writes it back through a
//! temporary file, so no change is lost and no reader sees half a file.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;

#[derive(Debug, Clone)]
pub struct JsonFile {
    path: PathBuf,
}

impl JsonFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// When the file last changed. `None` before the first write.
    pub fn modified(&self) -> Option<SystemTime> {
        fs::metadata(&self.path).and_then(|m| m.modified()).ok()
    }

    /// The file's data, or the default before the first write.
    pub fn read<T: DeserializeOwned + Default>(&self) -> Result<T> {
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("could not read {}", self.path.display())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(T::default()),
            Err(e) => Err(e).with_context(|| format!("could not read {}", self.path.display())),
        }
    }

    /// Runs `f` on the file's data under the lock, and writes it back
    /// when `f` succeeds.
    pub fn change<T, R>(&self, f: impl FnOnce(&mut T) -> Result<R>) -> Result<R>
    where
        T: Serialize + DeserializeOwned + Default,
    {
        let dir = self
            .path
            .parent()
            .with_context(|| format!("{} has no folder", self.path.display()))?;
        fs::create_dir_all(dir).with_context(|| format!("could not create {}", dir.display()))?;
        let lock = File::create(with_suffix(&self.path, ".lock"))
            .with_context(|| format!("could not lock {}", self.path.display()))?;
        lock.lock()
            .with_context(|| format!("could not lock {}", self.path.display()))?;
        let mut data = self.read()?;
        let out = f(&mut data)?;
        let tmp = with_suffix(&self.path, ".tmp");
        let text = serde_json::to_string_pretty(&data)?;
        fs::write(&tmp, text).with_context(|| format!("could not write {}", tmp.display()))?;
        fs::rename(&tmp, &self.path)
            .with_context(|| format!("could not write {}", self.path.display()))?;
        Ok(out)
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
