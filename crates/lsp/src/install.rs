//! Installs language servers into the servers folder, from the pinned
//! list in `servers.json`. `scripts/update-lsp-pins.sh` writes that list.
//!
//! Release files are checked against the pinned SHA-256, unpacked into a
//! temp folder and then renamed into place, so a failed install leaves
//! nothing behind. npm packages go into one shared `npm` folder, with
//! exact versions and without install scripts.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use kopling_syntax::Language;
use serde::{Deserialize, Serialize};

use crate::installed::{self, Entry};
use crate::servers::candidates;

#[derive(Debug, Deserialize)]
struct Recipe {
    version: String,
    /// The project's home page.
    home: String,
    /// By target, like `linux-x86_64`.
    #[serde(default)]
    files: BTreeMap<String, ReleaseFile>,
    npm: Option<Npm>,
}

#[derive(Debug, Deserialize)]
struct ReleaseFile {
    url: String,
    sha256: String,
    /// The program, relative to the unpacked folder.
    bin: String,
}

#[derive(Debug, Deserialize)]
struct Npm {
    /// With exact versions, like `intelephense@1.18.5`.
    packages: Vec<String>,
    /// The programs to use, and the package each comes from.
    bins: BTreeMap<String, String>,
}

impl Npm {
    /// The pinned version of `package`.
    fn version(&self, package: &str) -> Option<&str> {
        self.packages.iter().find_map(|spec| {
            let (name, version) = spec.rsplit_once('@')?;
            (name == package).then_some(version)
        })
    }
}

/// KOPLING_SERVERS_JSON swaps in another list, for tests.
static RECIPES: LazyLock<BTreeMap<String, Recipe>> = LazyLock::new(|| {
    let custom = std::env::var_os("KOPLING_SERVERS_JSON")
        .filter(|path| !path.is_empty())
        .map(|path| fs::read_to_string(&path).expect("read KOPLING_SERVERS_JSON"));
    let text = custom.as_deref().unwrap_or(include_str!("../servers.json"));
    serde_json::from_str(text).expect("servers.json is valid")
});

/// What installing a language's server would do, to show before asking.
#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    /// The language family, like "Python".
    pub language: &'static str,
    pub server: String,
    pub version: String,
    /// The download, or the npm packages.
    pub source: String,
    pub home: String,
    /// The servers folder.
    pub folder: String,
}

/// How far an install got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Downloading,
    Unpacking,
    /// npm is downloading and installing.
    Npm,
}

/// Set KOPLING_NO_LSP_INSTALL=1 to never install servers.
pub fn disabled() -> bool {
    std::env::var_os("KOPLING_NO_LSP_INSTALL").is_some_and(|v| !v.is_empty() && v != "0")
}

/// What would be installed for `language`, or None if kopling
/// can't install its server here: no recipe for this OS and CPU, no npm,
/// or installs are turned off.
pub fn plan(language: Language) -> Option<Plan> {
    if disabled() {
        return None;
    }
    let family = language.family();
    let (name, recipe) = recipe_for(family)?;
    let source = match (&recipe.npm, recipe.files.get(&target())) {
        (Some(npm), _) => {
            which::which("npm").ok()?;
            format!("npm: {}", npm.packages.join(", "))
        }
        (None, Some(file)) => file.url.clone(),
        (None, None) => return None,
    };
    Some(Plan {
        language: family.family_name(),
        server: name.to_string(),
        version: recipe.version.clone(),
        source,
        home: recipe.home.clone(),
        folder: installed::servers_dir()?.display().to_string(),
    })
}

/// Installs the server for `language`, calling `progress` as it goes.
/// Blocks until done.
pub fn install(language: Language, progress: impl Fn(Step)) -> Result<Plan> {
    let plan = plan(language).with_context(|| {
        format!(
            "kopling can't install a {} server here",
            language.family_name()
        )
    })?;
    let dir = installed::servers_dir().context("no folder for language servers")?;
    let recipe = &RECIPES[&plan.server];
    let entries = match &recipe.npm {
        Some(npm) => install_npm(&dir, recipe, npm, &progress)?,
        None => {
            let file = &recipe.files[&target()];
            let agent = kopling_fetch::agent();
            install_release(&dir, &plan.server, recipe, file, &agent, &progress)?
        }
    };

    let mut manifest = installed::load(&dir);
    manifest.servers.extend(entries);
    installed::save(&dir, &manifest)?;
    Ok(plan)
}

/// A server kopling installed for a language.
#[derive(Debug, Clone)]
pub struct Installed {
    pub server: String,
    pub version: String,
    /// The program.
    pub path: PathBuf,
    /// The pinned version, when the installed one differs from it.
    pub update: Option<String>,
}

/// The server kopling installed for `language`, if any.
pub fn installed(language: Language) -> Option<Installed> {
    let (name, recipe) = recipe_for(language.family())?;
    let dir = installed::servers_dir()?;
    let manifest = installed::load(&dir);
    let entry = manifest.servers.get(name)?;
    let path = dir.join(&entry.path);
    if !path.is_file() {
        return None;
    }
    let outdated = programs(name, recipe).iter().any(|(bin, pinned)| {
        manifest
            .servers
            .get(*bin)
            .is_none_or(|entry| entry.version != *pinned)
    });
    Some(Installed {
        server: name.to_string(),
        version: entry.version.clone(),
        path,
        update: outdated.then(|| recipe.version.clone()),
    })
}

/// The newer pinned version, if `path` is a server kopling
/// installed for `family` and it is out of date.
pub(crate) fn update_for(family: Language, path: &Path) -> Option<String> {
    let (name, recipe) = recipe_for(family)?;
    let dir = installed::servers_dir()?;
    let manifest = installed::load(&dir);
    let ours = programs(name, recipe).iter().any(|(bin, _)| {
        manifest
            .servers
            .get(*bin)
            .is_some_and(|entry| dir.join(&entry.path) == path)
    });
    if !ours {
        return None;
    }
    installed(family)?.update
}

/// Removes the server kopling installed for `language`. A server
/// still running from it keeps working on Unix.
pub fn remove(language: Language) -> Result<Installed> {
    let family = language.family();
    let found = installed(family)
        .with_context(|| format!("kopling didn't install a {} server", family.family_name()))?;
    let (name, recipe) = recipe_for(family).context("no recipe")?;
    let dir = installed::servers_dir().context("no folder for language servers")?;
    match &recipe.npm {
        Some(npm) => {
            let packages: Vec<&str> = npm
                .packages
                .iter()
                .filter_map(|spec| Some(spec.rsplit_once('@')?.0))
                .collect();
            run_npm(&dir.join("npm"), "uninstall", &packages)?;
        }
        None => match fs::remove_dir_all(dir.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("remove {}", dir.join(name).display()));
            }
            _ => {}
        },
    }
    let mut manifest = installed::load(&dir);
    for (bin, _) in programs(name, recipe) {
        manifest.servers.remove(bin);
    }
    installed::save(&dir, &manifest)?;
    Ok(found)
}

/// Each program a recipe installs, with its pinned version.
fn programs<'a>(name: &'a str, recipe: &'a Recipe) -> Vec<(&'a str, &'a str)> {
    match &recipe.npm {
        Some(npm) => npm
            .bins
            .iter()
            .map(|(bin, package)| {
                let version = npm.version(package).unwrap_or(&recipe.version);
                (bin.as_str(), version)
            })
            .collect(),
        None => vec![(name, recipe.version.as_str())],
    }
}

/// The first of the family's servers that has a recipe.
fn recipe_for(family: Language) -> Option<(&'static str, &'static Recipe)> {
    candidates(family)
        .0
        .iter()
        .find_map(|(program, _)| Some((*program, RECIPES.get(*program)?)))
}

/// Like `linux-x86_64`, as the recipes name targets.
fn target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Unpacks into `<dir>/<name>/<version>`, and removes older versions.
fn install_release(
    dir: &Path,
    name: &str,
    recipe: &Recipe,
    file: &ReleaseFile,
    agent: &kopling_fetch::Agent,
    progress: &impl Fn(Step),
) -> Result<Vec<(String, Entry)>> {
    progress(Step::Downloading);
    let bytes = kopling_fetch::download(agent, &file.url)?;
    let file_name = file.url.rsplit('/').next().unwrap_or(&file.url);
    kopling_fetch::check_sha256(&bytes, &file.sha256, file_name)?;

    progress(Step::Unpacking);
    let home = dir.join(name);
    fs::create_dir_all(&home)?;
    let tmp = home.join(format!(".new-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let unpacked = kopling_fetch::unpack(&bytes, file_name, &tmp).and_then(|()| {
        let bin = tmp.join(&file.bin);
        if !bin.is_file() {
            bail!("{} is not in {file_name}", file.bin);
        }
        kopling_fetch::make_executable(&bin)
    });
    if let Err(e) = unpacked {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }

    let dest = home.join(&recipe.version);
    let _ = fs::remove_dir_all(&dest);
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e).with_context(|| format!("move into {}", dest.display()));
    }
    remove_others(&home, &recipe.version);

    let path = PathBuf::from(name).join(&recipe.version).join(&file.bin);
    let entry = Entry {
        version: recipe.version.clone(),
        path,
    };
    Ok(vec![(name.to_string(), entry)])
}

/// Removes older versions. A server still running from one keeps working.
fn remove_others(home: &Path, keep: &str) {
    let Ok(entries) = fs::read_dir(home) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name() != keep {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn install_npm(
    dir: &Path,
    recipe: &Recipe,
    npm: &Npm,
    progress: &impl Fn(Step),
) -> Result<Vec<(String, Entry)>> {
    progress(Step::Npm);
    let prefix = dir.join("npm");
    fs::create_dir_all(&prefix)?;
    run_npm(&prefix, "install", &npm.packages)?;

    npm.bins
        .iter()
        .map(|(bin, package)| {
            let rel = npm_bin(&prefix, bin)
                .with_context(|| format!("npm installed no {bin}"))?
                .strip_prefix(dir)?
                .to_path_buf();
            let version = npm.version(package).unwrap_or(&recipe.version);
            let entry = Entry {
                version: version.to_string(),
                path: rel,
            };
            Ok((bin.clone(), entry))
        })
        .collect()
}

/// Runs `npm <command>` in the `prefix` folder, for `packages`.
fn run_npm(prefix: &Path, command: &str, packages: &[impl AsRef<std::ffi::OsStr>]) -> Result<()> {
    let program = which::which("npm").context("npm is not installed")?;
    let out = Command::new(program)
        .arg(command)
        .arg("--prefix")
        .arg(prefix)
        .args([
            "--ignore-scripts",
            "--save-exact",
            "--no-audit",
            "--no-fund",
        ])
        .args(packages)
        .output()
        .context("run npm")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("npm {command} failed: {}", err.trim());
    }
    Ok(())
}

/// npm puts programs in `node_modules/.bin`.
fn npm_bin(prefix: &Path, bin: &str) -> Option<PathBuf> {
    Some(prefix.join("node_modules/.bin").join(bin)).filter(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;

    /// Serves `body` once, at any path, over plain HTTP.
    fn serve_once(body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/server.gz", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        });
        url
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    }

    fn recipe(version: &str) -> Recipe {
        Recipe {
            version: version.into(),
            home: "https://example.com".into(),
            files: BTreeMap::new(),
            npm: None,
        }
    }

    #[test]
    fn the_pinned_list_is_valid() {
        assert!(RECIPES.len() >= 9);
        for (name, recipe) in RECIPES.iter() {
            assert!(
                recipe.npm.is_some() == recipe.files.is_empty(),
                "{name} needs files or npm, not both"
            );
            if let Some(npm) = &recipe.npm {
                for package in npm.bins.values() {
                    assert!(npm.version(package).is_some(), "{name}: {package}");
                }
            }
            for file in recipe.files.values() {
                assert!(file.url.starts_with("https://"), "{name}");
                assert_eq!(file.sha256.len(), 64, "{name}");
            }
        }
        for family in [
            Language::Rust,
            Language::Python,
            Language::JavaScript,
            Language::C,
            Language::Php,
            Language::Lua,
            Language::Bash,
            Language::Zig,
            Language::Hcl,
        ] {
            assert!(recipe_for(family).is_some(), "{family:?}");
        }
        assert!(recipe_for(Language::Go).is_none());
    }

    #[test]
    fn installs_a_release_and_replaces_older_versions() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("srv/0.9")).unwrap();

        let bytes = gzip(b"#!/bin/sh\n");
        let file = ReleaseFile {
            url: serve_once(bytes.clone()),
            sha256: kopling_fetch::sha256(&bytes),
            bin: "server".into(),
        };
        let steps = std::cell::RefCell::new(Vec::new());
        let entries = install_release(
            dir,
            "srv",
            &recipe("1.0"),
            &file,
            &kopling_fetch::agent(),
            &|step| steps.borrow_mut().push(step),
        )
        .unwrap();

        assert_eq!(*steps.borrow(), [Step::Downloading, Step::Unpacking]);
        let (program, entry) = &entries[0];
        assert_eq!(program, "srv");
        assert_eq!(entry.path, Path::new("srv/1.0/server"));
        assert!(dir.join(&entry.path).is_file());
        assert!(!dir.join("srv/0.9").exists());
        let left: Vec<_> = fs::read_dir(dir.join("srv")).unwrap().collect();
        assert_eq!(left.len(), 1, "no temp folder left behind");
    }

    #[test]
    fn a_wrong_checksum_leaves_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let bytes = gzip(b"#!/bin/sh\n");
        let file = ReleaseFile {
            url: serve_once(bytes),
            sha256: "0".repeat(64),
            bin: "server".into(),
        };
        let err = install_release(
            tmp.path(),
            "srv",
            &recipe("1.0"),
            &file,
            &kopling_fetch::agent(),
            &|_| {},
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("checksum mismatch"));
        assert!(!tmp.path().join("srv").exists());
    }

    #[test]
    fn a_missing_program_leaves_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let bytes = gzip(b"#!/bin/sh\n");
        let file = ReleaseFile {
            url: serve_once(bytes.clone()),
            sha256: kopling_fetch::sha256(&bytes),
            bin: "elsewhere/server".into(),
        };
        assert!(
            install_release(
                tmp.path(),
                "srv",
                &recipe("1.0"),
                &file,
                &kopling_fetch::agent(),
                &|_| {},
            )
            .is_err()
        );
        let left: Vec<_> = fs::read_dir(tmp.path().join("srv")).unwrap().collect();
        assert!(left.is_empty());
    }
}
