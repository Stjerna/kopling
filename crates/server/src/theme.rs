//! Themes: which one the user picked, the colors they changed, and theme
//! files of their own.
//!
//! The page knows the built-in themes and every color's default. A theme
//! file is JSON in the themes folder, next to the settings file:
//!
//! ```json
//! { "name": "Nord", "base": "dark", "colors": { "bg": "#2e3440", "accent": "#88c0d0" } }
//! ```
//!
//! Colors are named like the page's CSS variables, without the `--`.
//! Colors a theme leaves out come from its base, the light or dark theme.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::settings;

/// Color name to CSS color.
pub type Colors = BTreeMap<String, String>;

/// Theme ids of theme files start with this, then the file name without `.json`.
const FILE_PREFIX: &str = "file:";

/// What the user picked. Kept in the settings file.
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    /// A built-in theme's id, or `file:` and a theme file's name. Empty
    /// follows the system's light or dark mode.
    #[serde(default)]
    pub chosen: String,
    /// Colors the user changed, by theme id. Each theme keeps its own.
    #[serde(default)]
    pub custom: BTreeMap<String, Colors>,
}

impl Choice {
    pub fn is_default(&self) -> bool {
        self.chosen.is_empty() && self.custom.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Base {
    #[default]
    Light,
    Dark,
}

/// A theme file, as written on disk.
#[derive(Debug, Serialize, Deserialize)]
struct ThemeFile {
    /// The file's name when left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    base: Base,
    #[serde(default)]
    colors: Colors,
}

#[derive(Debug, Serialize)]
pub struct FileTheme {
    /// `file:` and the file name without `.json`.
    id: String,
    name: String,
    base: Base,
    colors: Colors,
}

#[derive(Debug, Serialize)]
pub struct Themes {
    #[serde(flatten)]
    choice: Choice,
    /// Theme files, by name.
    files: Vec<FileTheme>,
    /// Where theme files go. `None` when there is no folder for settings.
    folder: Option<PathBuf>,
    /// What is wrong with theme files that did not load, or loaded in part.
    problems: Vec<String>,
}

/// A theme to save as a new file.
#[derive(Deserialize)]
pub struct NewTheme {
    name: String,
    base: Base,
    colors: Colors,
}

fn themes_dir() -> Option<PathBuf> {
    Some(settings::config_dir()?.join("themes"))
}

/// The picked theme, the changed colors, and the theme files.
pub fn list() -> Themes {
    let folder = themes_dir();
    let (files, problems) = folder.as_deref().map(read_files).unwrap_or_default();
    Themes {
        choice: settings::read().theme,
        files,
        folder,
        problems,
    }
}

/// Saves the picked theme and changed colors.
pub fn choose(choice: Choice) -> Result<Themes> {
    let choice = check_choice(choice)?;
    let mut settings = settings::read();
    settings.theme = choice;
    settings::write(&settings)?;
    Ok(list())
}

/// Writes a new theme file and picks it.
pub fn save(theme: NewTheme) -> Result<Themes> {
    let Some(dir) = themes_dir() else {
        bail!("could not find a folder to save themes in");
    };
    let id = write_file(&dir, theme)?;
    let mut settings = settings::read();
    // The file has the changed colors now.
    settings.theme.custom.remove(&id);
    settings.theme.chosen = id;
    settings::write(&settings)?;
    Ok(list())
}

/// Writes `theme` to a new file in `dir`. Returns the new theme's id.
fn write_file(dir: &Path, theme: NewTheme) -> Result<String> {
    let name = theme.name.trim();
    if name.is_empty() {
        bail!("give the theme a name");
    }
    if name.chars().count() > 60 {
        bail!("keep the name under 60 characters");
    }
    let stem = file_stem(name);
    if stem.is_empty() {
        bail!("put a letter or number in the name");
    }
    let colors = check_colors(theme.colors).map_err(anyhow::Error::msg)?;
    std::fs::create_dir_all(dir)?;
    let file = dir.join(format!("{stem}.json"));
    if file.exists() {
        bail!("there is already a theme file called {stem}.json; pick another name");
    }
    let body = ThemeFile {
        name: Some(name.to_string()),
        base: theme.base,
        colors,
    };
    std::fs::write(&file, serde_json::to_vec_pretty(&body)?)
        .with_context(|| format!("could not save {}", file.display()))?;
    Ok(format!("{FILE_PREFIX}{stem}"))
}

/// A file name for a theme: lowercase letters and digits, with dashes
/// between words.
fn file_stem(name: &str) -> String {
    let mut stem = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            stem.push(c);
        } else if !stem.is_empty() && !stem.ends_with('-') {
            stem.push('-');
        }
    }
    stem.trim_end_matches('-').to_string()
}

/// The theme files in `dir`, by name, and what is wrong with the bad ones.
/// Bad colors are left out, and the rest of their file still loads.
fn read_files(dir: &Path) -> (Vec<FileTheme>, Vec<String>) {
    let mut files = Vec::new();
    let mut problems = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (files, problems);
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    for path in paths {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let label = format!("{stem}.json");
        let parsed = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<ThemeFile>(&bytes).map_err(|e| e.to_string())
            });
        let theme = match parsed {
            Ok(theme) => theme,
            Err(e) => {
                problems.push(format!("{label}: {e}"));
                continue;
            }
        };
        let mut colors = Colors::new();
        for (key, value) in theme.colors {
            // Written like the CSS variable, which is fine too.
            let key = key.strip_prefix("--").map(str::to_string).unwrap_or(key);
            match check_color(&key, &value) {
                Ok(()) => {
                    colors.insert(key, value);
                }
                Err(e) => problems.push(format!("{label}: {e}")),
            }
        }
        files.push(FileTheme {
            id: format!("{FILE_PREFIX}{stem}"),
            name: theme
                .name
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| stem.to_string()),
            base: theme.base,
            colors,
        });
    }
    files.sort_by_key(|f| f.name.to_lowercase());
    (files, problems)
}

fn check_choice(choice: Choice) -> Result<Choice> {
    if choice.chosen.len() > 200 {
        bail!("that theme id is too long");
    }
    let mut custom = BTreeMap::new();
    for (id, colors) in choice.custom {
        let colors = check_colors(colors).map_err(anyhow::Error::msg)?;
        // A theme with nothing changed needs no entry.
        if !colors.is_empty() {
            custom.insert(id, colors);
        }
    }
    Ok(Choice {
        chosen: choice.chosen,
        custom,
    })
}

fn check_colors(colors: Colors) -> Result<Colors, String> {
    for (key, value) in &colors {
        check_color(key, value)?;
    }
    Ok(colors)
}

/// Names are like CSS variable names. Values are plain CSS colors: hex,
/// names, or functions like `rgb()` and `color-mix()`. No `url()`, so a
/// theme file can't make the page load things from the web.
fn check_color(key: &str, value: &str) -> Result<(), String> {
    let name_ok = (1..=40).contains(&key.len())
        && key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !name_ok {
        return Err(format!(
            "`{key}` is not a color name; use names like `bg` or `hl-keyword`"
        ));
    }
    let value_ok = (1..=100).contains(&value.trim().len())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "#(),.%/ -+".contains(c))
        && !value.to_ascii_lowercase().contains("url");
    if !value_ok {
        return Err(format!(
            "`{key}` is not a color; use one like `#3b6fd8` or `rgb(59 111 216)`"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kopling-theme-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn colors(pairs: &[(&str, &str)]) -> Colors {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn file_stems_are_plain() {
        assert_eq!(file_stem("Nord"), "nord");
        assert_eq!(file_stem("  My Dark  Theme! "), "my-dark-theme");
        assert_eq!(file_stem("Solarized (light) 2"), "solarized-light-2");
        assert_eq!(file_stem("!!!"), "");
    }

    #[test]
    fn colors_are_checked() {
        assert!(check_color("bg", "#2e3440").is_ok());
        assert!(check_color("hl-keyword", "rgb(59 111 216 / 0.5)").is_ok());
        assert!(check_color("accent", "color-mix(in srgb, red 20%, blue)").is_ok());
        assert!(check_color("bg", "rebeccapurple").is_ok());
        assert!(check_color("Bg", "#fff").is_err());
        assert!(check_color("--bg", "#fff").is_err());
        assert!(check_color("bg", "").is_err());
        assert!(check_color("bg", "red; color: blue").is_err());
        assert!(check_color("bg", "url(http://example.com/x.png)").is_err());
        assert!(check_color("bg", "}").is_err());
    }

    #[test]
    fn theme_files_load_and_bad_parts_are_reported() {
        let dir = temp_dir("read");
        std::fs::write(
            dir.join("nord.json"),
            r##"{ "name": "Nord", "base": "dark", "colors": { "bg": "#2e3440", "text": "red; x" } }"##,
        )
        .unwrap();
        std::fs::write(
            dir.join("plain.json"),
            r##"{ "colors": { "--accent": "#ff0000" } }"##,
        )
        .unwrap();
        std::fs::write(dir.join("broken.json"), "{ nope").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a theme").unwrap();

        let (files, problems) = read_files(&dir);
        let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Nord", "plain"]);
        assert_eq!(files[0].id, "file:nord");
        assert_eq!(files[0].base, Base::Dark);
        assert_eq!(files[0].colors, colors(&[("bg", "#2e3440")]));
        assert_eq!(files[1].base, Base::Light);
        assert_eq!(files[1].colors, colors(&[("accent", "#ff0000")]));
        assert_eq!(problems.len(), 2);
        assert!(problems.iter().any(|p| p.starts_with("broken.json:")));
        assert!(problems.iter().any(|p| p.starts_with("nord.json: `text`")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saving_writes_a_new_file_once() {
        let dir = temp_dir("save");
        let theme = || NewTheme {
            name: "My Theme".into(),
            base: Base::Dark,
            colors: colors(&[("bg", "#000000")]),
        };
        assert_eq!(write_file(&dir, theme()).unwrap(), "file:my-theme");
        assert!(write_file(&dir, theme()).is_err());

        let (files, problems) = read_files(&dir);
        assert!(problems.is_empty());
        assert_eq!(files[0].name, "My Theme");
        assert_eq!(files[0].base, Base::Dark);
        assert_eq!(files[0].colors, colors(&[("bg", "#000000")]));

        let bad = NewTheme {
            name: "Bad".into(),
            base: Base::Light,
            colors: colors(&[("bg", "url(x)")]),
        };
        assert!(write_file(&dir, bad).is_err());
        assert!(!dir.join("bad.json").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn choices_drop_empty_themes_and_refuse_bad_colors() {
        let mut custom = BTreeMap::new();
        custom.insert("dark".to_string(), colors(&[("bg", "#111111")]));
        custom.insert("light".to_string(), Colors::new());
        let checked = check_choice(Choice {
            chosen: "dark".into(),
            custom,
        })
        .unwrap();
        assert_eq!(checked.custom.keys().collect::<Vec<_>>(), ["dark"]);

        let mut custom = BTreeMap::new();
        custom.insert("dark".to_string(), colors(&[("bg", "x;y")]));
        assert!(
            check_choice(Choice {
                chosen: String::new(),
                custom
            })
            .is_err()
        );
    }
}
