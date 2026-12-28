//! How code shows, as set in Settings: its font, size and tab width, the
//! size past which the Standard view folds a file, and whether changes
//! that are only whitespace are left out. Read from the server at the
//! start, and again when settings.json changes.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use gpui_kit::*;
use serde_json::Value;

use crate::settings::data::Status;

/// The server's defaults and limits: see its `settings::PLAIN`.
const SIZE: u32 = 13;
const SIZES: std::ops::RangeInclusive<u32> = 10..=24;
const TAB: u32 = 8;
const TABS: std::ops::RangeInclusive<u32> = 1..=16;
const FOLD: u32 = 400;

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    /// The font's family. `None` for the app's own.
    pub font: Option<String>,
    pub size: u32,
    pub tab: u32,
    /// A file with more changed lines starts folded. 0: none does.
    pub fold: u32,
    pub ignore_whitespace: bool,
}

impl Default for Code {
    fn default() -> Self {
        Code {
            font: None,
            size: SIZE,
            tab: TAB,
            fold: FOLD,
            ignore_whitespace: false,
        }
    }
}

impl Global for Code {}

impl Code {
    /// What `status` says, within the limits: a file changed by hand can
    /// say anything.
    pub fn read(status: &Status) -> Code {
        let value = |key: &str| status.settings.iter().find(|s| s.key == key)?.shown();
        let number = |key: &str, default: u32| {
            value(key)
                .and_then(Value::as_u64)
                .map_or(default, |n| u32::try_from(n).unwrap_or(u32::MAX))
        };
        Code {
            font: value("code_font")
                .and_then(Value::as_str)
                .map(|f| f.trim().to_string())
                .filter(|f| !f.is_empty()),
            size: number("code_size", SIZE).clamp(*SIZES.start(), *SIZES.end()),
            tab: number("tab_width", TAB).clamp(*TABS.start(), *TABS.end()),
            fold: number("fold_lines", FOLD),
            ignore_whitespace: value("ignore_whitespace") == Some(&Value::Bool(true)),
        }
    }
}

/// How code shows now.
pub fn of(cx: &App) -> Code {
    cx.try_global::<Code>().cloned().unwrap_or_default()
}

/// The size now, for the drawing code, which has no `App` at hand
/// everywhere. The same in every window.
static NOW: AtomicU32 = AtomicU32::new(SIZE);

/// The size of code in a file's diff.
pub fn size() -> f32 {
    NOW.load(Ordering::Relaxed) as f32
}

/// How tall each row of a diff is, at a line height of 1.6. Comments sit
/// in rows too, so small code keeps room for their text.
pub fn row_height() -> f32 {
    row_of(size())
}

fn row_of(size: f32) -> f32 {
    (size * 1.6).round().max(18.0)
}

/// Shows code as `code` says, from the next frame on.
pub fn set(code: Code, cx: &mut App) {
    if of(cx) == code {
        return;
    }
    NOW.store(code.size, Ordering::Relaxed);
    crate::diff::data::set_tab(code.tab as usize);
    let font = of(cx).font != code.font;
    cx.set_global(code);
    if font {
        crate::themes::sync_component(cx);
    }
    cx.refresh_windows();
}

/// Whether `font` is on this computer. GPUI takes a font's name as it
/// is, and can't lay out text in one that is missing.
pub fn installed(font: &str, cx: &App) -> bool {
    cx.text_system().all_font_names().iter().any(|f| f == font)
}

/// The font for code: the one that is set, if it is installed, else
/// `own`, the app's. The first `own` counts: later ones may be a font
/// set here.
pub fn family(own: &SharedString, cx: &App) -> SharedString {
    static OWN: OnceLock<SharedString> = OnceLock::new();
    let own = OWN.get_or_init(|| own.clone());
    match of(cx).font {
        Some(font) if installed(&font, cx) => font.into(),
        _ => own.clone(),
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's prelude has a `test` of its own.
    use super::{Code, row_of};
    use crate::settings::data::Status;

    fn status(json: &str) -> Status {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn left_out_settings_take_their_defaults() {
        assert_eq!(Code::read(&Status::default()), Code::default());
    }

    #[test]
    fn values_out_of_range_are_brought_in() {
        let code = Code::read(&status(
            r#"{"settings":[
                {"key":"code_font","value":" Fira Code "},
                {"key":"code_size","value":90,"default":13},
                {"key":"tab_width","value":0,"default":8},
                {"key":"fold_lines","value":0,"default":400},
                {"key":"ignore_whitespace","value":true,"default":false}
            ]}"#,
        ));
        assert_eq!(code.font.as_deref(), Some("Fira Code"));
        assert_eq!((code.size, code.tab, code.fold), (24, 1, 0));
        assert!(code.ignore_whitespace);
    }

    #[test]
    fn rows_grow_with_the_code_but_keep_room_for_comments() {
        assert_eq!(row_of(13.0), 21.0);
        assert_eq!(row_of(20.0), 32.0);
        assert_eq!(row_of(10.0), 18.0);
    }
}
