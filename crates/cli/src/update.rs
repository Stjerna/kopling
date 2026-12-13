//! Keeps a release build up to date.
//!
//! Once a day, a background thread asks GitHub for the latest release. If
//! it is newer, it downloads it, checks it against SHA256SUMS, and swaps
//! it in for the binary that is running. The new version starts next time.
//! When the release has the desktop app, it swaps that in too, next to
//! `kopling`, even if it wasn't there before. On macOS that's
//! `Kopling.app` as well, in `~/Applications`: see [`crate::bundle`].
//!
//! Only builds made by the release workflow do this: it sets
//! KOPLING_UPDATE_REPO at build time. Builds from source never update.
//!
//! To turn it off, set `"auto_update": false` in settings.json, set
//! KOPLING_NO_UPDATE=1, or create the file `no-update` in the config
//! folder. The install script makes that file when you pin a version.
//!
//! `kopling update` runs the same check right away.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use kopling_fetch::{check_sha256, download, find_in_archive, read_from_archive, unpack};

const REPO: Option<&str> = option_env!("KOPLING_UPDATE_REPO");
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Starts the check in the background, if it is due.
pub fn spawn() {
    let Some(repo) = REPO else { return };
    // No new builds to look for. `kopling update` says why.
    if target().is_none() {
        return;
    }
    if std::env::var_os("KOPLING_NO_UPDATE").is_some_and(|v| !v.is_empty() && v != "0") {
        return;
    }
    if kopling_dirs::config_dir().is_some_and(|dir| dir.join("no-update").exists()) {
        return;
    }
    if !kopling_server::auto_update_setting() {
        return;
    }
    let Some(stamp) = kopling_dirs::cache_dir().map(|dir| dir.join("last-update-check")) else {
        return;
    };
    if !due(&stamp) {
        return;
    }
    std::thread::spawn(move || match update(repo, Some(&stamp)) {
        Ok(Some(version)) => {
            eprintln!("Updated kopling to {version}. It starts next time you run it.")
        }
        Ok(None) => {}
        Err(e) => eprintln!("Could not update kopling: {e:#}"),
    });
}

/// Checks for a new release now, for `kopling update`.
pub fn run() -> Result<()> {
    let Some(repo) = REPO else {
        bail!("this build came from source, so it can't update itself. Build it again instead.");
    };
    let current = env!("CARGO_PKG_VERSION");
    if target().is_none() {
        bail!(
            "there are no new builds for Intel Macs, so v{current} is the last. Build it from source to get newer versions."
        );
    }
    let stamp = kopling_dirs::cache_dir().map(|dir| dir.join("last-update-check"));
    match update(repo, stamp.as_deref())? {
        Some(version) => println!("Updated kopling from v{current} to {version}."),
        None => println!("kopling v{current} is up to date."),
    }
    Ok(())
}

fn due(stamp: &Path) -> bool {
    let last = fs::metadata(stamp).and_then(|m| m.modified());
    match last.map(|t| SystemTime::now().duration_since(t)) {
        Ok(Ok(age)) => age >= CHECK_EVERY,
        // A stamp from the future means the clock moved. Check again.
        Ok(Err(_)) => true,
        Err(_) => true,
    }
}

/// Returns the new version, if it installed one.
fn update(repo: &str, stamp: Option<&Path>) -> Result<Option<String>> {
    let agent = kopling_fetch::agent();

    let latest = latest_tag(&agent, repo)?;
    // Write the stamp once the check worked, so a network error tries
    // again next run, but a failed download waits a day.
    if let Some(stamp) = stamp {
        if let Some(dir) = stamp.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(stamp, &latest)?;
    }

    let current = env!("CARGO_PKG_VERSION");
    if !newer(&latest, current) {
        return Ok(None);
    }

    let target = target().context("there are no builds for this computer")?;
    let file = format!("kopling-{target}.{ARCHIVE}");
    let base = format!("https://github.com/{repo}/releases/download/{latest}");
    let archive = download(&agent, &format!("{base}/{file}"))?;
    let sums = String::from_utf8(download(&agent, &format!("{base}/SHA256SUMS"))?)?;
    let expected = sums
        .lines()
        .filter_map(|line| line.split_once(char::is_whitespace))
        .find(|(_, name)| name.trim().trim_start_matches('*') == file)
        .map(|(sum, _)| sum.to_lowercase())
        .with_context(|| format!("{file} is not in SHA256SUMS"))?;
    check_sha256(&archive, &expected, &file)?;

    let exe = fs::canonicalize(std::env::current_exe()?)?;
    let apps = crate::bundle::applications().filter(|_| cfg!(target_os = "macos"));
    install(&archive, &file, &exe, apps.as_deref())?;
    Ok(Some(latest))
}

fn latest_tag(agent: &ureq::Agent, repo: &str) -> Result<String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let body = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .read_to_string()?;
    let json: serde_json::Value = serde_json::from_str(&body)?;
    json["tag_name"]
        .as_str()
        .map(str::to_string)
        .context("no tag_name in the latest release")
}

/// True if `tag` (like v0.2.0) is a higher version than `current` (0.1.1).
fn newer(tag: &str, current: &str) -> bool {
    fn parse(v: &str) -> Option<Vec<u64>> {
        v.trim_start_matches('v')
            .split('.')
            .map(|part| part.parse().ok())
            .collect()
    }
    match (parse(tag), parse(current)) {
        (Some(tag), Some(current)) => tag > current,
        _ => false,
    }
}

/// The release build for this computer. `None` on Intel Macs: v0.14.0
/// was their last build.
fn target() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("aarch64-apple-darwin")
    } else if cfg!(target_os = "macos") {
        None
    } else {
        Some("x86_64-unknown-linux-gnu")
    }
}

const ARCHIVE: &str = "tar.gz";
const BINARY: &str = "kopling";
/// The desktop app. Older releases don't have it.
const APP: &str = "kopling-desktop";
use crate::bundle::BUNDLE;

/// Swaps in the binaries from `archive`, called `name`, for `exe`, the
/// running `kopling`, and the app next to it, and `Kopling.app` in `apps`,
/// on macOS. The app goes first: if `kopling` then fails, the next check
/// tries both again.
fn install(archive: &[u8], name: &str, exe: &Path, apps: Option<&Path>) -> Result<()> {
    let binary = read_from_archive(archive, name, BINARY)?;
    if let Some(app) = find_in_archive(archive, name, APP)? {
        replace(&exe.with_file_name(APP), &app)?;
    }
    if let Some(apps) = apps {
        let dir = exe.parent().context("the binary has no folder")?;
        replace_bundle(archive, name, apps, dir)?;
    }
    replace(exe, &binary)
}

/// Swaps in `Kopling.app` from `archive`, in `apps`, when the archive has
/// it. It unpacks in `apps` first, then renames it into place, so a crash
/// never leaves half a bundle. The one older releases put in `old_dir`,
/// next to `kopling`, goes.
fn replace_bundle(archive: &[u8], name: &str, apps: &Path, old_dir: &Path) -> Result<()> {
    fs::create_dir_all(apps).with_context(|| format!("create {}", apps.display()))?;
    let dir = apps;
    let staging = dir.join(".kopling-update");
    let _ = fs::remove_dir_all(&staging);
    let swapped = (|| {
        // The whole archive unpacks; only the bundle is kept.
        unpack(archive, name, &staging)?;
        let new = staging.join(BUNDLE);
        if !new.is_dir() {
            return Ok(());
        }
        let path = dir.join(BUNDLE);
        let old = dir.join(format!(".{BUNDLE}.old"));
        let _ = fs::remove_dir_all(&old);
        if path.exists() {
            fs::rename(&path, &old)?;
        }
        if let Err(e) = fs::rename(&new, &path) {
            let _ = fs::rename(&old, &path);
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&old);
        let _ = fs::remove_dir_all(old_dir.join(BUNDLE));
        crate::bundle::register(&path);
        Ok(())
    })();
    let _ = fs::remove_dir_all(&staging);
    swapped
}

/// Writes `bytes` next to `path`, then renames it into place, so a crash
/// never leaves half a binary.
fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("the binary has no folder")?;
    let name = path.file_name().context("the binary has no name")?;
    let new = dir.join(format!(".{}.new", name.to_string_lossy()));
    fs::write(&new, bytes).with_context(|| format!("write to {}", dir.display()))?;

    fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
    if let Err(e) = fs::rename(&new, path) {
        let _ = fs::remove_file(&new);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{install, newer, replace_bundle};
    use std::os::unix::fs::PermissionsExt;

    /// A tar.gz of `files`, as the release workflow packs them.
    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = tar::Builder::new(Vec::new());
        for (name, body) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(&mut header, name, *body).unwrap();
        }
        let tar = tar.into_inner().unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &tar).unwrap();
        gz.finish().unwrap()
    }

    #[test]
    fn swaps_in_kopling_and_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("kopling");
        std::fs::write(&exe, "old").unwrap();
        let app = dir.path().join("kopling-desktop");
        // No app before: it comes with the update.
        let bytes = archive(&[("kopling", b"new"), ("kopling-desktop", b"app")]);
        let apps = tempfile::tempdir().unwrap();
        install(&bytes, "kopling-x.tar.gz", &exe, Some(apps.path())).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(&app).unwrap(), b"app");
        for file in [&exe, &app] {
            let mode = std::fs::metadata(file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        // Only the two binaries, no temp files left.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn swaps_in_kopling_alone_from_an_archive_without_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("kopling");
        std::fs::write(&exe, "old").unwrap();
        let app = dir.path().join("kopling-desktop");
        std::fs::write(&app, "mine").unwrap();
        let apps = tempfile::tempdir().unwrap();
        let apps = Some(apps.path());
        install(&archive(&[("kopling", b"new")]), "k.tar.gz", &exe, apps).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(&app).unwrap(), b"mine");
        assert!(install(&archive(&[("other", b"x")]), "k.tar.gz", &exe, apps).is_err());
    }

    #[test]
    fn swaps_in_the_bundle_whole_and_leaves_nothing_else() {
        let home = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir_in(home.path()).unwrap();
        let bin = home.path().join("bin");
        let old = dir.path().join("Kopling.app/Contents/MacOS");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("gone"), "old").unwrap();
        // One an older release left next to kopling.
        std::fs::create_dir_all(bin.join("Kopling.app/Contents")).unwrap();
        let bytes = archive(&[
            ("kopling", b"new"),
            ("Kopling.app/Contents/MacOS/kopling-desktop", b"app"),
            ("Kopling.app/Contents/Info.plist", b"plist"),
        ]);
        replace_bundle(&bytes, "k.tar.gz", dir.path(), &bin).unwrap();
        let app = dir
            .path()
            .join("Kopling.app/Contents/MacOS/kopling-desktop");
        assert_eq!(std::fs::read(&app).unwrap(), b"app");
        let mode = std::fs::metadata(&app).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        // The old bundle is gone whole, not merged into.
        assert!(!old.join("gone").exists());
        // Only the bundle: no staging left.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        // The one next to kopling is gone too.
        assert!(!bin.join("Kopling.app").exists());
        // An archive without one leaves the bundle there.
        replace_bundle(&archive(&[("kopling", b"x")]), "k.tar.gz", dir.path(), &bin).unwrap();
        assert!(app.exists());
        // An Applications folder that isn't there yet gets made.
        let apps = home.path().join("Applications");
        replace_bundle(&bytes, "k.tar.gz", &apps, &bin).unwrap();
        assert!(apps.join("Kopling.app/Contents/Info.plist").exists());
    }

    #[test]
    fn compares_versions() {
        assert!(newer("v0.2.0", "0.1.1"));
        assert!(newer("v0.1.10", "0.1.9"));
        assert!(!newer("v0.1.1", "0.1.1"));
        assert!(!newer("v0.1.0", "0.1.1"));
        assert!(!newer("v0.2.0-beta", "0.1.1"));
    }
}
