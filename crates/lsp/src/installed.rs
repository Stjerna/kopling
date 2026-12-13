//! The servers kopling installed itself. `installed.json` in the
//! servers folder lists each program and where it is.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// The folder installed servers go in. KOPLING_SERVERS_DIR moves it,
/// for tests.
pub fn servers_dir() -> Option<PathBuf> {
    match std::env::var_os("KOPLING_SERVERS_DIR") {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
        _ => kopling_dirs::data_dir().map(|dir| dir.join("servers")),
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Manifest {
    /// By program name, like `rust-analyzer`.
    #[serde(default)]
    pub servers: BTreeMap<String, Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub version: String,
    /// The program, relative to the servers folder.
    pub path: PathBuf,
}

/// An empty list if the file is missing or broken.
pub(crate) fn load(dir: &Path) -> Manifest {
    fs::read(dir.join("installed.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Writes a copy first and renames it into place, so a crash never leaves
/// half a file.
pub(crate) fn save(dir: &Path, manifest: &Manifest) -> Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(".installed.json.new");
    fs::write(&tmp, serde_json::to_vec_pretty(manifest)?)?;
    fs::rename(&tmp, dir.join("installed.json"))?;
    Ok(())
}
