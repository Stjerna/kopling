//! Colors, so the app looks like kopling. The theme picked in Settings
//! changes them: see `themes`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

use gpui_kit::{FontStyle, FontWeight, HighlightStyle, Hsla, Rgba, Window, WindowAppearance};

use crate::diff::data::Syntax;
use crate::themes::logic::{self, Colors, Decor, Scheme, Theme};

#[derive(Clone, Copy)]
pub struct Palette {
    /// The theme is dark: light text on a dark ground.
    pub dark: bool,
    /// What the theme draws besides its colors.
    pub decor: Decor,
    pub bg: Hsla,
    pub surface: Hsla,
    pub surface_2: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub added: Hsla,
    pub added_bg: Hsla,
    pub removed: Hsla,
    pub removed_bg: Hsla,
    pub modified: Hsla,
    pub renamed: Hsla,
    pub repos: [Hsla; 6],
    /// The branch graph's lanes.
    pub lanes: [Hsla; 8],
    pub syntax: SyntaxColors,
}

/// Syntax colors, after One Light and One Dark.
#[derive(Clone, Copy)]
pub struct SyntaxColors {
    keyword: Hsla,
    function: Hsla,
    r#type: Hsla,
    string: Hsla,
    number: Hsla,
    comment: Hsla,
    property: Hsla,
    parameter: Hsla,
    attribute: Hsla,
    punctuation: Hsla,
}

impl SyntaxColors {
    /// How a stretch of code shows.
    pub fn style(&self, syntax: Syntax) -> HighlightStyle {
        let color = |color: Hsla| HighlightStyle {
            color: Some(color),
            ..Default::default()
        };
        match syntax {
            Syntax::Keyword => color(self.keyword),
            Syntax::Function => color(self.function),
            Syntax::Type => color(self.r#type),
            Syntax::String => color(self.string),
            Syntax::Number => color(self.number),
            Syntax::Comment => HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..color(self.comment)
            },
            Syntax::Property => color(self.property),
            Syntax::Parameter => color(self.parameter),
            Syntax::Attribute => color(self.attribute),
            Syntax::Punctuation => color(self.punctuation),
            Syntax::Emphasis => HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            },
            Syntax::Strong => HighlightStyle {
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        }
    }
}

/// Dark colors whatever the window says, for `shot`, whose window is
/// always light.
static FORCE_DARK: AtomicBool = AtomicBool::new(false);

/// Shows the dark colors from now on, in every window. A theme that is
/// light or dark whatever the system says stays as it is.
pub fn force_dark() {
    FORCE_DARK.store(true, Ordering::Relaxed);
}

/// Whether the window shows the system's dark mode, or `shot` asked for it.
pub fn system_dark(appearance: WindowAppearance) -> bool {
    FORCE_DARK.load(Ordering::Relaxed)
        || matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        )
}

/// The palettes that show: one when the system is light, one when it is
/// dark. The same one twice when the theme picks light or dark itself.
/// `None` until the saved theme is read: the built-in light and dark.
static ACTIVE: RwLock<Option<(Palette, Palette)>> = RwLock::new(None);

/// Shows `light` in light windows and `dark` in dark ones, from the next
/// frame on. See `themes`, which works them out from the saved theme.
pub fn set_active(light: Palette, dark: Palette) {
    if let Ok(mut active) = ACTIVE.write() {
        *active = Some((light, dark));
    }
}

impl Palette {
    pub fn of(window: &Window) -> Palette {
        Self::when(system_dark(window.appearance()))
    }

    /// A card's edge on the canvas. In a dark theme the border is close
    /// to the card and the ground, so cards melt in when zoomed out: the
    /// edge leans toward the quiet text there.
    pub fn card_edge(&self) -> Hsla {
        if self.dark {
            self.border.blend(self.muted.opacity(0.35))
        } else {
            self.border
        }
    }

    /// The palette that shows when the system is dark, or light.
    pub fn when(system_dark: bool) -> Palette {
        let active = ACTIVE.read().ok().and_then(|a| *a);
        match (active, system_dark) {
            (Some((_, dark)), true) => dark,
            (Some((light, _)), false) => light,
            (None, true) => Self::dark(),
            (None, false) => Self::light(),
        }
    }

    /// The built-in light theme.
    pub fn light() -> Palette {
        static LIGHT: OnceLock<Palette> = OnceLock::new();
        *LIGHT.get_or_init(|| Self::of_theme(&logic::built_in()[0], None))
    }

    /// The built-in dark theme.
    pub fn dark() -> Palette {
        static DARK: OnceLock<Palette> = OnceLock::new();
        *DARK.get_or_init(|| Self::of_theme(&logic::built_in()[1], None))
    }

    /// `theme`'s colors, with the ones the user changed on top.
    pub fn of_theme(theme: &Theme, custom: Option<&Colors>) -> Palette {
        let colors = logic::resolve(theme, custom);
        let c = |id: &str| -> Hsla {
            let v = colors.get(id).copied().unwrap_or(logic::Rgba::hex(0));
            Rgba {
                r: v.r,
                g: v.g,
                b: v.b,
                a: v.a,
            }
            .into()
        };
        Palette {
            dark: theme.base == Scheme::Dark,
            decor: theme.decor,
            bg: c("bg"),
            surface: c("surface"),
            surface_2: c("surface-2"),
            border: c("border"),
            text: c("text"),
            muted: c("muted"),
            accent: c("accent"),
            added: c("added"),
            added_bg: c("added-bg"),
            removed: c("removed"),
            removed_bg: c("removed-bg"),
            modified: c("modified"),
            renamed: c("renamed"),
            repos: std::array::from_fn(|i| c(&format!("repo-{i}"))),
            lanes: std::array::from_fn(|i| c(&format!("lane-{i}"))),
            syntax: SyntaxColors {
                keyword: c("hl-keyword"),
                function: c("hl-function"),
                r#type: c("hl-type"),
                string: c("hl-string"),
                number: c("hl-number"),
                comment: c("hl-comment"),
                property: c("hl-property"),
                parameter: c("hl-parameter"),
                attribute: c("hl-attribute"),
                punctuation: c("hl-punctuation"),
            },
        }
    }

    /// The color a file's change status shows in.
    pub fn status(&self, status: &str) -> Hsla {
        match status {
            "added" => self.added,
            "deleted" => self.removed,
            "renamed" | "copied" => self.renamed,
            _ => self.modified,
        }
    }
}
