use kopling_git::FileChange;
use sha2::{Digest, Sha256};

/// A hash of what a diff shows: each file's paths, status and changed
/// lines. Equal hashes mean the summary still fits the diff. Stable
/// across kopling versions, since it is stored.
pub fn diff_hash(files: &[FileChange]) -> String {
    let mut hash = Sha256::new();
    for f in files {
        for path in [&f.old_path, &f.new_path] {
            let path = path.as_deref().map(|p| p.to_string_lossy());
            hash.update(path.as_deref().unwrap_or("").as_bytes());
            hash.update([0]);
        }
        hash.update(format!("{:?}", f.status).as_bytes());
        for hunk in &f.hunks {
            for line in &hunk.lines {
                hash.update(format!("{:?}", line.kind).as_bytes());
                hash.update(line.content.as_bytes());
                hash.update([0]);
            }
        }
    }
    hash.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
