//! Finds a server program: on PATH, among the servers kopling
//! installed, or among the ones Neovim's Mason installed.

use std::path::PathBuf;

use serde::Serialize;

use crate::installed;

/// Where a program was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Path,
    /// Installed by kopling.
    Installed,
    Mason,
}

/// The folders to look in after PATH.
pub(crate) struct Places {
    servers: Option<PathBuf>,
    mason: Option<PathBuf>,
}

impl Places {
    pub(crate) fn current() -> Self {
        Self {
            servers: installed::servers_dir(),
            mason: kopling_dirs::mason_bin_dir(),
        }
    }

    /// PATH comes first, so a server you installed yourself always wins.
    pub(crate) fn find(&self, program: &str) -> Option<(PathBuf, Source)> {
        if let Ok(path) = which::which(program) {
            return Some((path, Source::Path));
        }
        if let Some(dir) = &self.servers
            && let Some(entry) = installed::load(dir).servers.get(program)
            && let path = dir.join(&entry.path)
            && path.is_file()
        {
            return Some((path, Source::Installed));
        }
        let mason = self.mason.as_deref().filter(|dir| dir.is_dir())?;
        let path = which::which_in(program, Some(mason), mason).ok()?;
        Some((path, Source::Mason))
    }
}

/// Finds `program` in the usual places.
pub(crate) fn lookup(program: &str) -> Option<PathBuf> {
    Places::current().find(program).map(|(path, _)| path)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::installed::{Entry, Manifest};

    const PROGRAM: &str = "kopling-test-server";

    fn executable(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "#!/bin/sh\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn places(servers: &Path, mason: &Path) -> Places {
        Places {
            servers: Some(servers.to_path_buf()),
            mason: Some(mason.to_path_buf()),
        }
    }

    #[test]
    fn finds_nothing_in_empty_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let places = places(&tmp.path().join("servers"), &tmp.path().join("mason"));
        assert_eq!(places.find(PROGRAM), None);
    }

    #[test]
    fn finds_mason_programs() {
        let tmp = tempfile::tempdir().unwrap();
        let mason = tmp.path().join("mason");
        let program = mason.join(PROGRAM);
        executable(&program);
        let places = places(&tmp.path().join("servers"), &mason);
        assert_eq!(places.find(PROGRAM), Some((program, Source::Mason)));
    }

    #[test]
    fn installed_servers_come_before_mason() {
        let tmp = tempfile::tempdir().unwrap();
        let servers = tmp.path().join("servers");
        let mason = tmp.path().join("mason");
        executable(&mason.join(PROGRAM));
        let rel = PathBuf::from("test-server/1.0/bin/server");
        executable(&servers.join(&rel));
        let mut manifest = Manifest::default();
        manifest.servers.insert(
            PROGRAM.into(),
            Entry {
                version: "1.0".into(),
                path: rel.clone(),
            },
        );
        installed::save(&servers, &manifest).unwrap();

        let places = places(&servers, &mason);
        assert_eq!(
            places.find(PROGRAM),
            Some((servers.join(rel), Source::Installed))
        );
    }

    #[test]
    fn skips_installed_servers_whose_file_is_gone() {
        let tmp = tempfile::tempdir().unwrap();
        let servers = tmp.path().join("servers");
        let mut manifest = Manifest::default();
        manifest.servers.insert(
            PROGRAM.into(),
            Entry {
                version: "1.0".into(),
                path: "gone".into(),
            },
        );
        installed::save(&servers, &manifest).unwrap();
        let places = places(&servers, &tmp.path().join("mason"));
        assert_eq!(places.find(PROGRAM), None);
    }
}
