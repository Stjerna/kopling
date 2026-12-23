//! Themes: the built-in ones from `themes.json`, the user's theme files
//! from `/api/theme`, which one shows, and every color a theme can set. No
//! GPUI: colors are plain [`Rgba`], and `theme.rs` makes the palette of
//! them.
//!
//! The server keeps the choice in settings.json (`theme`), so every
//! window shows the same theme.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Color name to CSS color, as a theme file has them.
pub type Colors = BTreeMap<String, String>;

/// Light or dark: a theme's base, whose colors it starts from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    #[default]
    Light,
    Dark,
}

impl Scheme {
    pub fn name(self) -> &'static str {
        match self {
            Scheme::Light => "light",
            Scheme::Dark => "dark",
        }
    }
}

/// What a built-in theme draws besides its colors: see `decor.rs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decor {
    #[default]
    None,
    Christmas,
    Pride,
}

/// A theme: colors on top of the light or dark one.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub base: Scheme,
    #[serde(default)]
    pub colors: Colors,
    #[serde(default)]
    pub decor: Decor,
    /// From a theme file, not built in.
    #[serde(skip)]
    pub file: bool,
}

/// What the user picked. Kept in the settings file.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Choice {
    /// A built-in theme's id, or `file:` and a theme file's name. Empty
    /// follows the system's light or dark mode.
    #[serde(default)]
    pub chosen: String,
    /// Colors the user changed, by theme id. Each theme keeps its own.
    #[serde(default)]
    pub custom: BTreeMap<String, Colors>,
}

/// `/api/theme`: the choice, and the user's theme files.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Themes {
    #[serde(flatten)]
    pub choice: Choice,
    #[serde(default)]
    pub files: Vec<Theme>,
    /// Where theme files go.
    #[serde(default)]
    pub folder: Option<String>,
    /// What is wrong with theme files, one line each.
    #[serde(default)]
    pub problems: Vec<String>,
}

/// The id that follows the system's light or dark mode.
pub const SYSTEM: &str = "";

/// Every color a theme can set, in groups, with a name for people.
pub const COLOR_GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Page",
        &[
            ("bg", "Background"),
            ("surface", "Panels"),
            ("surface-2", "Panels, second shade"),
            ("border", "Borders"),
            ("text", "Text"),
            ("muted", "Quiet text"),
            ("accent", "Accent"),
        ],
    ),
    (
        "Changes",
        &[
            ("added", "Added"),
            ("added-bg", "Added, background"),
            ("removed", "Removed"),
            ("removed-bg", "Removed, background"),
            ("modified", "Changed"),
            ("renamed", "Renamed"),
        ],
    ),
    (
        "Code",
        &[
            ("hl-keyword", "Keywords"),
            ("hl-function", "Functions"),
            ("hl-type", "Types"),
            ("hl-string", "Strings"),
            ("hl-number", "Numbers and constants"),
            ("hl-comment", "Comments"),
            ("hl-property", "Properties"),
            ("hl-parameter", "Parameters"),
            ("hl-attribute", "Attributes"),
            ("hl-punctuation", "Punctuation"),
        ],
    ),
    (
        "Repos on one canvas",
        &[
            ("repo-0", "Repo 1"),
            ("repo-1", "Repo 2"),
            ("repo-2", "Repo 3"),
            ("repo-3", "Repo 4"),
            ("repo-4", "Repo 5"),
            ("repo-5", "Repo 6"),
        ],
    ),
    (
        "Branch graph",
        &[
            ("lane-0", "Lane 1"),
            ("lane-1", "Lane 2"),
            ("lane-2", "Lane 3"),
            ("lane-3", "Lane 4"),
            ("lane-4", "Lane 5"),
            ("lane-5", "Lane 6"),
            ("lane-6", "Lane 7"),
            ("lane-7", "Lane 8"),
        ],
    ),
];

/// Each color's own value in the light and the dark theme.
const BASE: &[(&str, u32, u32)] = &[
    ("bg", 0xf7f7f5, 0x161615),
    ("surface", 0xffffff, 0x20201e),
    ("surface-2", 0xf0f0ec, 0x2a2a27),
    ("border", 0xd9d9d3, 0x3a3a36),
    ("text", 0x1c1c1a, 0xececea),
    ("muted", 0x66665f, 0xa0a098),
    ("accent", 0x3b6fd8, 0x7aa2f7),
    ("added", 0x1f8a4c, 0x5cc98a),
    ("added-bg", 0xe3f4e9, 0x183224),
    ("removed", 0xc8372d, 0xf07a70),
    ("removed-bg", 0xfbe6e4, 0x3a1d1a),
    ("modified", 0xb7791f, 0xe0b053),
    ("renamed", 0x7a52c7, 0xb195f0),
    ("hl-keyword", 0xa626a4, 0xc678dd),
    ("hl-function", 0x4078f2, 0x61afef),
    ("hl-type", 0xb07a00, 0xe5c07b),
    ("hl-string", 0x3b8a3a, 0x98c379),
    ("hl-number", 0x986801, 0xd19a66),
    ("hl-comment", 0x8a8b91, 0x7f848e),
    ("hl-property", 0x0184bc, 0x56b6c2),
    ("hl-parameter", 0xc45500, 0xe5a07b),
    ("hl-attribute", 0xd23f31, 0xe06c75),
    ("hl-punctuation", 0x6b6c72, 0x9da5b4),
    ("repo-0", 0x2f6fdc, 0x74a4ff),
    ("repo-1", 0x0b8494, 0x3bc9db),
    ("repo-2", 0xd9480f, 0xff8a4c),
    ("repo-3", 0xc2255c, 0xf06595),
    ("repo-4", 0x5f3dc4, 0xa78bfa),
    ("repo-5", 0x5c6670, 0xadb5bd),
    // Lanes read on light and dark alike.
    ("lane-0", 0x3b82f6, 0x3b82f6),
    ("lane-1", 0xe8590c, 0xe8590c),
    ("lane-2", 0x2f9e44, 0x2f9e44),
    ("lane-3", 0xae3ec9, 0xae3ec9),
    ("lane-4", 0xd6336c, 0xd6336c),
    ("lane-5", 0x0c8599, 0x0c8599),
    ("lane-6", 0xf08c00, 0xf08c00),
    ("lane-7", 0x7048e8, 0x7048e8),
];

/// Every color's name, in the groups' order.
pub fn color_ids() -> impl Iterator<Item = &'static str> {
    COLOR_GROUPS
        .iter()
        .flat_map(|(_, colors)| colors.iter().map(|(id, _)| *id))
}

/// The built-in themes, from `themes.json`. Light and dark are the
/// base colors, in [`BASE`].
pub fn built_in() -> &'static [Theme] {
    static BUILT_IN: OnceLock<Vec<Theme>> = OnceLock::new();
    BUILT_IN.get_or_init(|| serde_json::from_str(include_str!("themes.json")).unwrap_or_default())
}

/// Built-in themes, then the user's theme files.
pub fn all_themes(themes: Option<&Themes>) -> Vec<Theme> {
    let mut all = built_in().to_vec();
    if let Some(themes) = themes {
        all.extend(themes.files.iter().map(|f| Theme {
            file: true,
            ..f.clone()
        }));
    }
    all
}

/// The theme that shows for `chosen`: the system's light or dark one
/// when nothing is chosen, or when the chosen theme file is gone.
pub fn active_theme<'a>(chosen: &str, all: &'a [Theme], system_dark: bool) -> &'a Theme {
    let found = (chosen != SYSTEM)
        .then(|| all.iter().find(|t| t.id == chosen))
        .flatten();
    found.unwrap_or_else(|| {
        let id = if system_dark { "dark" } else { "light" };
        all.iter()
            .find(|t| t.id == id)
            .unwrap_or_else(|| &built_in()[0])
    })
}

/// A color as the screen shows it: red, green, blue and alpha, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub fn hex(rgb: u32) -> Rgba {
        let byte = |shift: u32| ((rgb >> shift) & 0xff) as f32 / 255.0;
        Rgba {
            r: byte(16),
            g: byte(8),
            b: byte(0),
            a: 1.0,
        }
    }

    /// `#rrggbb`, for a color picker. Alpha is left out.
    pub fn to_hex(self) -> String {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!(
            "#{:02x}{:02x}{:02x}",
            byte(self.r),
            byte(self.g),
            byte(self.b)
        )
    }
}

/// `id`'s own color in the light or dark theme. `None` for a name that
/// isn't a color.
pub fn base_color(base: Scheme, id: &str) -> Option<Rgba> {
    let (_, light, dark) = BASE.iter().find(|(name, _, _)| *name == id)?;
    Some(Rgba::hex(match base {
        Scheme::Light => *light,
        Scheme::Dark => *dark,
    }))
}

/// Every color of `theme` with `custom` on top, by name: the changed
/// color, else the theme's, else its base's. A color the app can't read
/// keeps the one under it.
pub fn resolve(theme: &Theme, custom: Option<&Colors>) -> BTreeMap<&'static str, Rgba> {
    color_ids()
        .filter_map(|id| {
            let set = [custom.and_then(|c| c.get(id)), theme.colors.get(id)];
            let color = set
                .into_iter()
                .flatten()
                .find_map(|v| parse_color(v))
                .or_else(|| base_color(theme.base, id))?;
            Some((id, color))
        })
        .collect()
}

/// The server's rules for a color, and one the app can read. No `url()`:
/// a theme can't load things from the web.
pub fn is_color(value: &str) -> bool {
    let v = value.trim();
    !v.is_empty()
        && v.len() <= 100
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || "#(),.%/ +-".contains(c))
        && !v.to_ascii_lowercase().contains("url")
        && parse_color(v).is_some()
}

/// Reads a CSS color: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`,
/// `rgba()`, `hsl()`, `hsla()`, a color's name, or `transparent`. Others
/// that a browser knows, like `color-mix()` or `oklch()`, give `None`.
pub fn parse_color(value: &str) -> Option<Rgba> {
    let v = value.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        return parse_hex(hex);
    }
    if v == "transparent" {
        return Some(Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        });
    }
    if let Some((name, rest)) = v.split_once('(') {
        let args = rest.strip_suffix(')')?;
        return match name.trim() {
            "rgb" | "rgba" => parse_rgb(args),
            "hsl" | "hsla" => parse_hsl(args),
            _ => None,
        };
    }
    named(&v).map(Rgba::hex)
}

fn parse_hex(hex: &str) -> Option<Rgba> {
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|d| d * 17);
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let bytes: Vec<u8> = match hex.len() {
        3 | 4 => (0..hex.len()).map(digit).collect::<Option<_>>()?,
        6 | 8 => (0..hex.len()).step_by(2).map(pair).collect::<Option<_>>()?,
        _ => return None,
    };
    Some(Rgba {
        r: bytes[0] as f32 / 255.0,
        g: bytes[1] as f32 / 255.0,
        b: bytes[2] as f32 / 255.0,
        a: bytes.get(3).map_or(1.0, |a| *a as f32 / 255.0),
    })
}

/// The parts inside `rgb(…)` or `hsl(…)`: three, then maybe alpha,
/// split by commas, spaces or a `/`.
fn parts(args: &str) -> Option<(Vec<&str>, Option<&str>)> {
    let (main, alpha) = match args.split_once('/') {
        Some((main, alpha)) => (main, Some(alpha.trim())),
        None => (args, None),
    };
    let mut items: Vec<&str> = main
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect();
    let alpha = match (alpha, items.len()) {
        (Some(a), 3) => Some(a),
        (None, 4) => items.pop(),
        (None, 3) => None,
        _ => return None,
    };
    Some((items, alpha))
}

fn number(s: &str) -> Option<f32> {
    let n: f32 = s.parse().ok()?;
    n.is_finite().then_some(n)
}

/// A number, or a percentage of `full`.
fn amount(s: &str, full: f32) -> Option<f32> {
    match s.strip_suffix('%') {
        Some(p) => Some(number(p)? / 100.0 * full),
        None => number(s),
    }
}

fn alpha(s: Option<&str>) -> Option<f32> {
    s.map_or(Some(1.0), |a| amount(a, 1.0).map(|a| a.clamp(0.0, 1.0)))
}

fn parse_rgb(args: &str) -> Option<Rgba> {
    let (items, a) = parts(args)?;
    let channel = |s: &str| amount(s, 255.0).map(|v| (v / 255.0).clamp(0.0, 1.0));
    Some(Rgba {
        r: channel(items[0])?,
        g: channel(items[1])?,
        b: channel(items[2])?,
        a: alpha(a)?,
    })
}

fn parse_hsl(args: &str) -> Option<Rgba> {
    let (items, a) = parts(args)?;
    let hue = number(items[0].trim_end_matches("deg"))?.rem_euclid(360.0) / 360.0;
    let percent = |s: &str| -> Option<f32> {
        let n = number(s.strip_suffix('%').unwrap_or(s))?;
        Some((n / 100.0).clamp(0.0, 1.0))
    };
    let (s, l) = (percent(items[1])?, percent(items[2])?);
    // As CSS Color 4 turns HSL into RGB.
    let f = |n: f32| {
        let k = (n + hue * 12.0) % 12.0;
        l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    Some(Rgba {
        r: f(0.0),
        g: f(8.0),
        b: f(4.0),
        a: alpha(a)?,
    })
}

/// The CSS color names.
fn named(name: &str) -> Option<u32> {
    const NAMES: &[(&str, u32)] = &[
        ("aliceblue", 0xf0f8ff),
        ("antiquewhite", 0xfaebd7),
        ("aqua", 0x00ffff),
        ("aquamarine", 0x7fffd4),
        ("azure", 0xf0ffff),
        ("beige", 0xf5f5dc),
        ("bisque", 0xffe4c4),
        ("black", 0x000000),
        ("blanchedalmond", 0xffebcd),
        ("blue", 0x0000ff),
        ("blueviolet", 0x8a2be2),
        ("brown", 0xa52a2a),
        ("burlywood", 0xdeb887),
        ("cadetblue", 0x5f9ea0),
        ("chartreuse", 0x7fff00),
        ("chocolate", 0xd2691e),
        ("coral", 0xff7f50),
        ("cornflowerblue", 0x6495ed),
        ("cornsilk", 0xfff8dc),
        ("crimson", 0xdc143c),
        ("cyan", 0x00ffff),
        ("darkblue", 0x00008b),
        ("darkcyan", 0x008b8b),
        ("darkgoldenrod", 0xb8860b),
        ("darkgray", 0xa9a9a9),
        ("darkgreen", 0x006400),
        ("darkgrey", 0xa9a9a9),
        ("darkkhaki", 0xbdb76b),
        ("darkmagenta", 0x8b008b),
        ("darkolivegreen", 0x556b2f),
        ("darkorange", 0xff8c00),
        ("darkorchid", 0x9932cc),
        ("darkred", 0x8b0000),
        ("darksalmon", 0xe9967a),
        ("darkseagreen", 0x8fbc8f),
        ("darkslateblue", 0x483d8b),
        ("darkslategray", 0x2f4f4f),
        ("darkslategrey", 0x2f4f4f),
        ("darkturquoise", 0x00ced1),
        ("darkviolet", 0x9400d3),
        ("deeppink", 0xff1493),
        ("deepskyblue", 0x00bfff),
        ("dimgray", 0x696969),
        ("dimgrey", 0x696969),
        ("dodgerblue", 0x1e90ff),
        ("firebrick", 0xb22222),
        ("floralwhite", 0xfffaf0),
        ("forestgreen", 0x228b22),
        ("fuchsia", 0xff00ff),
        ("gainsboro", 0xdcdcdc),
        ("ghostwhite", 0xf8f8ff),
        ("gold", 0xffd700),
        ("goldenrod", 0xdaa520),
        ("gray", 0x808080),
        ("green", 0x008000),
        ("greenyellow", 0xadff2f),
        ("grey", 0x808080),
        ("honeydew", 0xf0fff0),
        ("hotpink", 0xff69b4),
        ("indianred", 0xcd5c5c),
        ("indigo", 0x4b0082),
        ("ivory", 0xfffff0),
        ("khaki", 0xf0e68c),
        ("lavender", 0xe6e6fa),
        ("lavenderblush", 0xfff0f5),
        ("lawngreen", 0x7cfc00),
        ("lemonchiffon", 0xfffacd),
        ("lightblue", 0xadd8e6),
        ("lightcoral", 0xf08080),
        ("lightcyan", 0xe0ffff),
        ("lightgoldenrodyellow", 0xfafad2),
        ("lightgray", 0xd3d3d3),
        ("lightgreen", 0x90ee90),
        ("lightgrey", 0xd3d3d3),
        ("lightpink", 0xffb6c1),
        ("lightsalmon", 0xffa07a),
        ("lightseagreen", 0x20b2aa),
        ("lightskyblue", 0x87cefa),
        ("lightslategray", 0x778899),
        ("lightslategrey", 0x778899),
        ("lightsteelblue", 0xb0c4de),
        ("lightyellow", 0xffffe0),
        ("lime", 0x00ff00),
        ("limegreen", 0x32cd32),
        ("linen", 0xfaf0e6),
        ("magenta", 0xff00ff),
        ("maroon", 0x800000),
        ("mediumaquamarine", 0x66cdaa),
        ("mediumblue", 0x0000cd),
        ("mediumorchid", 0xba55d3),
        ("mediumpurple", 0x9370db),
        ("mediumseagreen", 0x3cb371),
        ("mediumslateblue", 0x7b68ee),
        ("mediumspringgreen", 0x00fa9a),
        ("mediumturquoise", 0x48d1cc),
        ("mediumvioletred", 0xc71585),
        ("midnightblue", 0x191970),
        ("mintcream", 0xf5fffa),
        ("mistyrose", 0xffe4e1),
        ("moccasin", 0xffe4b5),
        ("navajowhite", 0xffdead),
        ("navy", 0x000080),
        ("oldlace", 0xfdf5e6),
        ("olive", 0x808000),
        ("olivedrab", 0x6b8e23),
        ("orange", 0xffa500),
        ("orangered", 0xff4500),
        ("orchid", 0xda70d6),
        ("palegoldenrod", 0xeee8aa),
        ("palegreen", 0x98fb98),
        ("paleturquoise", 0xafeeee),
        ("palevioletred", 0xdb7093),
        ("papayawhip", 0xffefd5),
        ("peachpuff", 0xffdab9),
        ("peru", 0xcd853f),
        ("pink", 0xffc0cb),
        ("plum", 0xdda0dd),
        ("powderblue", 0xb0e0e6),
        ("purple", 0x800080),
        ("rebeccapurple", 0x663399),
        ("red", 0xff0000),
        ("rosybrown", 0xbc8f8f),
        ("royalblue", 0x4169e1),
        ("saddlebrown", 0x8b4513),
        ("salmon", 0xfa8072),
        ("sandybrown", 0xf4a460),
        ("seagreen", 0x2e8b57),
        ("seashell", 0xfff5ee),
        ("sienna", 0xa0522d),
        ("silver", 0xc0c0c0),
        ("skyblue", 0x87ceeb),
        ("slateblue", 0x6a5acd),
        ("slategray", 0x708090),
        ("slategrey", 0x708090),
        ("snow", 0xfffafa),
        ("springgreen", 0x00ff7f),
        ("steelblue", 0x4682b4),
        ("tan", 0xd2b48c),
        ("teal", 0x008080),
        ("thistle", 0xd8bfd8),
        ("tomato", 0xff6347),
        ("turquoise", 0x40e0d0),
        ("violet", 0xee82ee),
        ("wheat", 0xf5deb3),
        ("white", 0xffffff),
        ("whitesmoke", 0xf5f5f5),
        ("yellow", 0xffff00),
        ("yellowgreen", 0x9acd32),
    ];
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// `choice` with `id` of the active theme set to `value`, or back to the
/// theme's own with `None`.
pub fn set_color(choice: &Choice, theme: &str, id: &str, value: Option<String>) -> Choice {
    let mut next = choice.clone();
    let colors = next.custom.entry(theme.to_string()).or_default();
    match value {
        Some(v) => {
            colors.insert(id.to_string(), v);
        }
        None => {
            colors.remove(id);
        }
    }
    if colors.is_empty() {
        next.custom.remove(theme);
    }
    next
}

/// How many colors of `theme` the user changed.
pub fn changed(choice: &Choice, theme: &str) -> usize {
    choice.custom.get(theme).map_or(0, |c| c.len())
}

/// `choice` with every change to `theme` taken back.
pub fn reset(choice: &Choice, theme: &str) -> Choice {
    let mut next = choice.clone();
    next.custom.remove(theme);
    next
}

/// After saving `theme` as a file: the server's answer, with the unsaved
/// changes to other themes kept.
pub fn after_save_as(unsaved: &Choice, theme: &str, saved: &Choice) -> Choice {
    let mut custom = unsaved.custom.clone();
    custom.remove(theme);
    custom.extend(saved.custom.clone());
    Choice {
        chosen: saved.chosen.clone(),
        custom,
    }
}

/// What a theme file needs: the theme's colors, then the changed ones.
pub fn file_colors(theme: &Theme, custom: Option<&Colors>) -> Colors {
    let mut colors = theme.colors.clone();
    colors.extend(custom.cloned().unwrap_or_default());
    colors
}

/// A theme file to show, for "Add your own theme files".
pub const EXAMPLE: &str = r##"{
  "name": "My theme",
  "base": "dark",
  "colors": {
    "bg": "#1e1e2e",
    "accent": "#f5c2e7",
    "hl-keyword": "#cba6f7"
  }
}"##;

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        }
    }

    fn close(a: Rgba, b: Rgba) -> bool {
        [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)]
            .iter()
            .all(|(x, y)| (x - y).abs() < 0.003)
    }

    #[test]
    fn built_in_themes_load_with_light_and_dark_first() {
        let all = built_in();
        assert!(all.len() >= 8);
        assert_eq!(all[0].id, "light");
        assert_eq!(all[1].id, "dark");
        assert_eq!(all[1].base, Scheme::Dark);
        assert!(all[0].colors.is_empty());
        let nord = all.iter().find(|t| t.id == "nord").unwrap();
        assert_eq!(nord.colors["bg"], "#2e3440");
        // Every built-in color is one the app reads, with a known name.
        for theme in all {
            for (id, value) in &theme.colors {
                assert!(base_color(Scheme::Light, id).is_some(), "{id}");
                assert!(is_color(value), "{}: {id} {value}", theme.id);
            }
        }
    }

    #[test]
    fn every_color_has_a_light_and_a_dark_value() {
        assert_eq!(color_ids().count(), BASE.len());
        for id in color_ids() {
            assert!(base_color(Scheme::Dark, id).is_some(), "{id}");
        }
        assert_eq!(base_color(Scheme::Dark, "bg"), Some(Rgba::hex(0x161615)));
        assert_eq!(base_color(Scheme::Light, "nope"), None);
    }

    #[test]
    fn the_system_theme_shows_when_nothing_or_a_gone_file_is_chosen() {
        let themes = Themes {
            files: vec![Theme {
                id: "file:mine".into(),
                name: "Mine".into(),
                base: Scheme::Dark,
                colors: Colors::new(),
                decor: Decor::None,
                file: false,
            }],
            ..Default::default()
        };
        let all = all_themes(Some(&themes));
        assert!(all.last().unwrap().file);
        assert_eq!(active_theme(SYSTEM, &all, false).id, "light");
        assert_eq!(active_theme(SYSTEM, &all, true).id, "dark");
        assert_eq!(active_theme("nord", &all, false).id, "nord");
        assert_eq!(active_theme("file:mine", &all, false).id, "file:mine");
        assert_eq!(active_theme("file:gone", &all, true).id, "dark");
    }

    #[test]
    fn reads_css_colors() {
        assert_eq!(parse_color("#3b6fd8"), Some(Rgba::hex(0x3b6fd8)));
        assert_eq!(parse_color(" #FFF "), Some(Rgba::hex(0xffffff)));
        assert!(close(
            parse_color("#ff000080").unwrap(),
            Rgba {
                a: 0.502,
                ..rgb(255, 0, 0)
            }
        ));
        assert_eq!(parse_color("#f00f"), Some(rgb(255, 0, 0)));
        assert!(close(
            parse_color("rgb(59 111 216)").unwrap(),
            rgb(59, 111, 216)
        ));
        assert!(close(
            parse_color("rgb(59, 111, 216)").unwrap(),
            rgb(59, 111, 216)
        ));
        assert!(close(
            parse_color("rgba(0, 0, 0, 0.5)").unwrap(),
            Rgba {
                a: 0.5,
                ..rgb(0, 0, 0)
            }
        ));
        assert!(close(
            parse_color("rgb(100% 0% 0% / 25%)").unwrap(),
            Rgba {
                a: 0.25,
                ..rgb(255, 0, 0)
            }
        ));
        assert!(close(
            parse_color("hsl(0 100% 50%)").unwrap(),
            rgb(255, 0, 0)
        ));
        assert!(close(
            parse_color("hsl(120deg, 100%, 25%)").unwrap(),
            rgb(0, 128, 0)
        ));
        assert!(close(
            parse_color("hsl(240 100% 50%)").unwrap(),
            rgb(0, 0, 255)
        ));
        assert_eq!(parse_color("RebeccaPurple"), Some(Rgba::hex(0x663399)));
        assert_eq!(parse_color("transparent").unwrap().a, 0.0);
        for bad in [
            "",
            "#12",
            "#gggggg",
            "rgb(1 2)",
            "nope",
            "color-mix(in srgb, red, blue)",
        ] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_color_follows_the_servers_rules() {
        assert!(is_color("#1e1e2e"));
        assert!(is_color("rgb(59 111 216)"));
        assert!(!is_color(""));
        assert!(!is_color("url(x)"));
        assert!(!is_color("red; x"));
        assert!(!is_color(&"#".repeat(101)));
    }

    #[test]
    fn hex_for_the_picker() {
        assert_eq!(Rgba::hex(0x3b6fd8).to_hex(), "#3b6fd8");
        assert_eq!(parse_color("#abc").unwrap().to_hex(), "#aabbcc");
    }

    #[test]
    fn changed_colors_win_then_the_themes_then_its_base() {
        let nord = built_in().iter().find(|t| t.id == "nord").unwrap();
        let custom: Colors = [("bg".to_string(), "#000000".to_string())].into();
        let colors = resolve(nord, Some(&custom));
        assert_eq!(colors["bg"], Rgba::hex(0));
        assert_eq!(colors["surface"], Rgba::hex(0x3b4252));
        // Nord sets no lanes: they come from the dark base.
        assert_eq!(colors["lane-0"], Rgba::hex(0x3b82f6));
        assert_eq!(colors.len(), color_ids().count());
        // A color the app can't read keeps the one under it.
        let odd: Colors = [("bg".to_string(), "oklch(0.5 0.1 200)".to_string())].into();
        assert_eq!(resolve(nord, Some(&odd))["bg"], Rgba::hex(0x2e3440));
    }

    #[test]
    fn colors_change_per_theme_and_reset() {
        let choice = Choice::default();
        let one = set_color(&choice, "nord", "bg", Some("#111".into()));
        assert_eq!(changed(&one, "nord"), 1);
        assert_eq!(changed(&one, "dark"), 0);
        let two = set_color(&one, "dark", "bg", Some("#222".into()));
        assert_eq!(reset(&two, "nord").custom.len(), 1);
        // Taking back the last change leaves no entry, as the server keeps it.
        assert_eq!(set_color(&one, "nord", "bg", None), choice);
    }

    #[test]
    fn saving_as_a_file_keeps_other_themes_changes() {
        let unsaved = set_color(
            &set_color(&Choice::default(), "nord", "bg", Some("#111".into())),
            "dark",
            "text",
            Some("#eee".into()),
        );
        let saved = Choice {
            chosen: "file:my-nord".into(),
            custom: Default::default(),
        };
        let next = after_save_as(&unsaved, "nord", &saved);
        assert_eq!(next.chosen, "file:my-nord");
        assert!(!next.custom.contains_key("nord"));
        assert_eq!(next.custom["dark"]["text"], "#eee");
        let nord = built_in().iter().find(|t| t.id == "nord").unwrap();
        let file = file_colors(nord, unsaved.custom.get("nord"));
        assert_eq!(file["bg"], "#111");
        assert_eq!(file["surface"], "#3b4252");
    }

    #[test]
    fn reads_the_servers_answer() {
        let json = r##"{"chosen":"file:mine","custom":{"dark":{"bg":"#000"}},
            "files":[{"id":"file:mine","name":"Mine","base":"dark","colors":{"bg":"#101010"}}],
            "folder":"/c/kopling/themes","problems":["bad.json: oops"]}"##;
        let themes: Themes = serde_json::from_str(json).unwrap();
        assert_eq!(themes.choice.chosen, "file:mine");
        assert_eq!(themes.choice.custom["dark"]["bg"], "#000");
        assert_eq!(themes.files[0].base, Scheme::Dark);
        assert!(!themes.files[0].file);
        assert_eq!(themes.problems.len(), 1);
    }
}
