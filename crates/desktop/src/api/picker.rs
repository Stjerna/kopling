//! Finding repos to open on this computer: `/api/browse`. The recent
//! ones are in [`super::repo::recent`].

use anyhow::Result;
use serde::Deserialize;

use crate::server::{Server, encode};

/// A folder and the folders in it, as `/api/browse` lists them.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct FolderList {
    pub path: String,
    pub parent: Option<String>,
    /// The folder is the top of a git repo.
    pub repo: bool,
    /// Its folders, sorted by name, hidden ones left out. At most 2,000.
    pub folders: Vec<Folder>,
}

/// One folder in a [`FolderList`].
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Folder {
    pub name: String,
    pub path: String,
    pub repo: bool,
}

/// The folders in `path`. An empty path lists the home folder, and `~`
/// works. An error is in the server's words, like "… does not exist".
pub fn browse(server: &Server, path: &str) -> Result<FolderList> {
    server.get("/api/browse", None, &format!("path={}", encode(path)))
}
