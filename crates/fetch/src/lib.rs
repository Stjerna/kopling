//! Downloads release files over HTTPS, checks their SHA-256, and unpacks
//! them. The updater and the language server installer share it.

use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
pub use ureq::Agent;

/// Release files can be large: clangd is over 100 MB unpacked.
const MAX_DOWNLOAD: u64 = 300 * 1024 * 1024;

/// An HTTP client with timeouts, so a stuck download gives up.
pub fn agent() -> Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into()
}

pub fn download(agent: &Agent, url: &str) -> Result<Vec<u8>> {
    let mut response = agent
        .get(url)
        .call()
        .with_context(|| format!("download {url}"))?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD)
        .read_to_vec()
        .with_context(|| format!("download {url}"))?;
    Ok(bytes)
}

/// Lowercase hex.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Fails unless `bytes` hash to `expected`. `name` is for the message.
pub fn check_sha256(bytes: &[u8], expected: &str, name: &str) -> Result<()> {
    if sha256(bytes) != expected.to_lowercase() {
        bail!("checksum mismatch for {name}");
    }
    Ok(())
}

/// The kinds of release files we can unpack, by file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Archive {
    /// One compressed file, like rust-analyzer's.
    Gz,
    TarGz,
    TarXz,
    Zip,
}

impl Archive {
    fn from_name(name: &str) -> Option<Self> {
        if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(Self::TarGz)
        } else if name.ends_with(".tar.xz") {
            Some(Self::TarXz)
        } else if name.ends_with(".zip") {
            Some(Self::Zip)
        } else if name.ends_with(".gz") {
            Some(Self::Gz)
        } else {
            None
        }
    }
}

/// Unpacks `bytes`, a file called `name`, into `dest`. A `.gz` file
/// becomes one executable file named without the `.gz`. Entries that
/// would land outside `dest` fail the whole unpack.
pub fn unpack(bytes: &[u8], name: &str, dest: &Path) -> Result<()> {
    let archive = Archive::from_name(name).with_context(|| format!("can't unpack {name}"))?;
    fs::create_dir_all(dest)?;
    match archive {
        Archive::Gz => {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(bytes).read_to_end(&mut out)?;
            let file = dest.join(name.trim_end_matches(".gz"));
            fs::write(&file, out)?;
            make_executable(&file)?;
        }
        Archive::TarGz => unpack_tar(flate2::read::GzDecoder::new(bytes), dest)?,
        Archive::TarXz => unpack_tar(lzma_rust2::XzReader::new(bytes, true), dest)?,
        Archive::Zip => zip::ZipArchive::new(Cursor::new(bytes))?
            .extract(dest)
            .with_context(|| format!("unpack {name}"))?,
    }
    Ok(())
}

fn unpack_tar(reader: impl Read, dest: &Path) -> Result<()> {
    let mut tar = tar::Archive::new(reader);
    for entry in tar.entries()? {
        let mut entry = entry?;
        // `unpack_in` refuses paths with `..` and returns false for them.
        if !entry.unpack_in(dest)? {
            bail!("{} points outside the folder", entry.path()?.display());
        }
    }
    Ok(())
}

/// The contents of the file called `file` anywhere in the archive `bytes`,
/// named `name`.
pub fn read_from_archive(bytes: &[u8], name: &str, file: &str) -> Result<Vec<u8>> {
    find_in_archive(bytes, name, file)?.with_context(|| format!("no {file} in {name}"))
}

/// [`read_from_archive`], with `None` when the archive has no `file`.
pub fn find_in_archive(bytes: &[u8], name: &str, file: &str) -> Result<Option<Vec<u8>>> {
    let archive = Archive::from_name(name).with_context(|| format!("can't unpack {name}"))?;
    let mut out = Vec::new();
    match archive {
        Archive::TarGz | Archive::TarXz => {
            let reader: Box<dyn Read> = if archive == Archive::TarGz {
                Box::new(flate2::read::GzDecoder::new(bytes))
            } else {
                Box::new(lzma_rust2::XzReader::new(bytes, true))
            };
            let mut tar = tar::Archive::new(reader);
            for entry in tar.entries()? {
                let mut entry = entry?;
                if entry.path()?.file_name() == Some(file.as_ref()) {
                    entry.read_to_end(&mut out)?;
                    return Ok(Some(out));
                }
            }
        }
        Archive::Zip => {
            let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
            if let Ok(mut entry) = zip.by_name(file) {
                entry.read_to_end(&mut out)?;
                return Ok(Some(out));
            }
        }
        Archive::Gz => {
            flate2::read::GzDecoder::new(bytes).read_to_end(&mut out)?;
            return Ok(Some(out));
        }
    }
    Ok(None)
}

pub fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn tar(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (path, data, mode) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(*mode);
            builder.append_data(&mut header, path, *data).unwrap();
        }
        builder.into_inner().unwrap()
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    }

    fn xz(bytes: &[u8]) -> Vec<u8> {
        let mut enc =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    }

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (path, data) in files {
            let options = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
            zip.start_file(*path, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn is_executable(path: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o111 != 0
    }

    #[test]
    fn unpacks_each_kind() {
        let files: &[(&str, &[u8], u32)] = &[
            ("pkg/bin/server", b"bin", 0o755),
            ("pkg/README", b"hi", 0o644),
        ];
        for (name, bytes) in [
            ("s.tar.gz", gzip(&tar(files))),
            ("s.tar.xz", xz(&tar(files))),
            (
                "s.zip",
                zip(&[("pkg/bin/server", b"bin"), ("pkg/README", b"hi")]),
            ),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            unpack(&bytes, name, tmp.path()).unwrap();
            let server = tmp.path().join("pkg/bin/server");
            assert_eq!(fs::read(&server).unwrap(), b"bin", "{name}");
            assert_eq!(
                fs::read(tmp.path().join("pkg/README")).unwrap(),
                b"hi",
                "{name}"
            );
            assert!(is_executable(&server), "{name}");
        }
    }

    #[test]
    fn unpacks_a_single_gz_file() {
        let tmp = tempfile::tempdir().unwrap();
        unpack(&gzip(b"bin"), "server-x86_64.gz", tmp.path()).unwrap();
        let server = tmp.path().join("server-x86_64");
        assert_eq!(fs::read(&server).unwrap(), b"bin");
        assert!(is_executable(&server));
    }

    #[test]
    fn refuses_paths_outside_the_folder() {
        // `tar::Builder` refuses `..` itself, so write the name by hand.
        let mut header = tar::Header::new_gnu();
        header.as_gnu_mut().unwrap().name[..9].copy_from_slice(b"../escape");
        header.set_size(1);
        header.set_mode(0o644);
        header.set_cksum();
        let mut builder = tar::Builder::new(Vec::new());
        builder.append(&header, &b"x"[..]).unwrap();
        let bytes = gzip(&builder.into_inner().unwrap());

        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("dest");
        assert!(unpack(&bytes, "evil.tar.gz", &dest).is_err());
        assert!(!tmp.path().join("escape").exists());
    }

    #[test]
    fn reads_one_file_from_an_archive() {
        let bytes = gzip(&tar(&[("dir/kopling", b"new", 0o755)]));
        assert_eq!(
            read_from_archive(&bytes, "a.tar.gz", "kopling").unwrap(),
            b"new"
        );
        let bytes = zip(&[("kopling", b"new")]);
        assert_eq!(
            read_from_archive(&bytes, "a.zip", "kopling").unwrap(),
            b"new"
        );
        assert!(read_from_archive(&bytes, "a.zip", "other").is_err());
        assert_eq!(find_in_archive(&bytes, "a.zip", "other").unwrap(), None);
        let bytes = gzip(&tar(&[("kopling", b"new", 0o755)]));
        assert_eq!(find_in_archive(&bytes, "a.tar.gz", "other").unwrap(), None);
    }

    #[test]
    fn checks_sha256() {
        let sum = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert_eq!(sha256(b"hello"), sum);
        assert!(check_sha256(b"hello", &sum.to_uppercase(), "x").is_ok());
        assert!(check_sha256(b"hellO", sum, "x").is_err());
    }
}
