//! WezTerm: `wezterm cli list` names every pane, its tty and folder;
//! `ps` says what runs in front. WezTerm can't say whether an agent is
//! busy. A pane whose screen asks you something counts as waiting for
//! you.
//!
//! Only when the WezTerm app runs: `wezterm cli` never starts it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::kind::Kind;
use crate::run::{Refused, run};
use crate::{Cx, Found, State, Terminal, fg};

/// How long one `wezterm cli` call may take.
const LIMIT: Duration = Duration::from_secs(2);

/// Where `wezterm` is: on PATH, else in WezTerm.app on macOS.
pub(crate) fn find() -> Option<PathBuf> {
    crate::run::which("wezterm").or_else(|| {
        let app = Path::new("/Applications/WezTerm.app/Contents/MacOS/wezterm");
        (cfg!(target_os = "macos") && app.is_file()).then(|| app.to_path_buf())
    })
}

/// WezTerm, with its `wezterm` command.
pub(crate) struct WezTerm<'a>(pub &'a Path);

#[derive(Debug, Deserialize, PartialEq)]
pub(crate) struct Pane {
    pub window_id: u64,
    pub pane_id: u64,
    #[serde(default)]
    pub title: String,
    /// Like `file://host/home/me/app`.
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub tty_name: Option<String>,
}

pub(crate) fn panes(json: &str) -> Result<Vec<Pane>> {
    serde_json::from_str(json).context("wezterm cli list")
}

/// The folder in a `file://` URL: the path after the host, decoded.
pub(crate) fn folder(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let path = &rest[rest.find('/')?..];
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    let path = String::from_utf8(out).ok()?;
    Some(PathBuf::from(path))
}

impl WezTerm<'_> {
    fn call(&self, args: &[&str], input: Option<&str>) -> Result<String> {
        let mut all = vec!["cli"];
        all.extend_from_slice(args);
        let out = run(self.0, &all, input, LIMIT)?;
        if !out.ok {
            bail!(Refused(format!(
                "wezterm cli {}: {}",
                args[0],
                out.stderr.trim()
            )));
        }
        Ok(out.stdout)
    }

    fn panes(&self) -> Result<Vec<Pane>> {
        panes(&self.call(&["list", "--format", "json"], None)?)
    }
}

impl Terminal for WezTerm<'_> {
    fn list(&self, cx: &Cx) -> Result<Vec<Found>> {
        let panes = self.panes()?;
        let programs = fg::every_tty()?;
        Ok(panes
            .into_iter()
            .filter_map(|p| {
                let program = programs.get(fg::short_tty(p.tty_name.as_deref()?))?;
                let cwd = folder(&p.cwd)?;
                fg::agent(p.pane_id.to_string(), program, cwd, &p.title, cx)
            })
            .collect())
    }

    /// The agent in `pane`, waiting for you when its screen asks
    /// something: Enter would answer it.
    fn get(&self, pane: &str, cx: &Cx) -> Option<Found> {
        let mut found = self.list(cx).ok()?.into_iter().find(|f| f.pane == pane)?;
        if found.state == State::Untold
            && self
                .call(&["get-text", "--pane-id", pane], None)
                .is_ok_and(|s| crate::asks(&s))
        {
            found.state = State::Blocked;
        }
        Some(found)
    }

    /// Pastes `text`, with paste markers when the program asks for them,
    /// so its lines stay one prompt, then presses Enter.
    fn send(&self, pane: &str, text: &str) -> Result<()> {
        self.call(&["send-text", "--pane-id", pane], Some(text))
            .context("couldn't type into the pane")?;
        // Give the program a moment to take the paste in, before Enter.
        std::thread::sleep(Duration::from_millis(300));
        self.call(&["send-text", "--pane-id", pane, "--no-paste", "\r"], None)
            .map(drop)
    }

    /// A new tab in WezTerm's first window.
    fn start(&self, repo: &Path, kind: Kind, args: &[String], cx: &Cx) -> Result<String> {
        let cwd = repo.to_str().context("the repo's path isn't text")?;
        let window = self
            .panes()?
            .first()
            .map(|p| p.window_id.to_string())
            .context("WezTerm has no window to open it in")?;
        let mut all = vec!["spawn", "--window-id", &window, "--cwd", cwd, "--"];
        all.push(cx.commands.of(kind));
        all.extend(args.iter().map(String::as_str));
        let pane = self.call(&all, None)?.trim().to_string();
        if pane.is_empty() || !pane.chars().all(|c| c.is_ascii_digit()) {
            bail!("wezterm cli spawn said {pane:?}, not a pane");
        }
        Ok(pane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_wezterm_says() {
        let json = r#"[
          {"window_id":0,"tab_id":0,"pane_id":3,"workspace":"default",
           "size":{"rows":40,"cols":120,"pixel_width":0,"pixel_height":0,"dpi":0},
           "title":"✳ Fix the login","cwd":"file://box/home/me/my%20app/",
           "cursor_x":0,"cursor_y":0,"cursor_shape":"Default","cursor_visibility":"Visible",
           "left_col":0,"top_row":0,"tab_title":"","window_title":"",
           "is_active":true,"is_zoomed":false,"tty_name":"/dev/pts/7"},
          {"window_id":0,"tab_id":1,"pane_id":4,"title":"","cwd":""}
        ]"#;
        let p = panes(json).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].pane_id, 3);
        assert_eq!(p[0].tty_name.as_deref(), Some("/dev/pts/7"));
        assert_eq!(folder(&p[0].cwd), Some("/home/me/my app/".into()));
        assert_eq!(folder(&p[1].cwd), None);
    }

    #[test]
    fn a_folder_comes_from_its_url() {
        assert_eq!(folder("file:///r"), Some("/r".into()));
        assert_eq!(folder("file://box/a%2Fb%zz"), Some("/a/b%zz".into()));
        assert_eq!(folder("https://box/r"), None);
    }
}
