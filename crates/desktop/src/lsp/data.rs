//! What `/api/lsp` answers, with no GPUI and no server: the server
//! tests in `crates/cli/tests/server.rs` take this file in, and read a
//! real answer into it.

use serde::Deserialize;

/// What installing a language's server would download, to show before
/// asking.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct InstallPlan {
    /// The language family, like "Python".
    pub language: String,
    pub server: String,
    pub version: String,
    /// The download, or the npm packages.
    pub source: String,
    /// The project's page.
    pub home: String,
    /// The servers folder.
    pub folder: String,
}

/// How far an install got.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallStep {
    Downloading,
    Unpacking,
    Npm,
}

/// Where an install stands.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum InstallState {
    Running { step: Option<InstallStep> },
    Done,
    Failed { error: String },
}

/// One install since the server started.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServerInstall {
    pub language: String,
    #[serde(flatten)]
    pub state: InstallState,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_installs() {
        let all: Vec<ServerInstall> = serde_json::from_str(
            r#"[{"language":"Python","state":"running","step":"npm"},
                {"language":"Rust","state":"running","step":null},
                {"language":"Zig","state":"done"},
                {"language":"Lua","state":"failed","error":"no network"}]"#,
        )
        .unwrap();
        assert_eq!(
            all[0].state,
            InstallState::Running {
                step: Some(InstallStep::Npm)
            }
        );
        assert_eq!(all[1].state, InstallState::Running { step: None });
        assert_eq!(all[2].state, InstallState::Done);
        assert_eq!(
            all[3].state,
            InstallState::Failed {
                error: "no network".into()
            }
        );
    }
}
