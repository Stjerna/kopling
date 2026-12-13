//! Text people write: comments, and later summaries, flags and what's
//! new.
//!
//! - [`comment_text`]: text as it was written, line breaks kept, with
//!   `code` and fenced code blocks as code.
//! - [`markdown`]: `#` headings, paragraphs, `-` and `1.` lists, fenced
//!   code, with **bold**, `code` and [links](target). `Markdown`.
//! - [`wrap`]: lays the blocks out in lines that fit a width, so a list
//!   of rows that are all one height can show them.
//! - `draw`: draws one laid-out line with GPUI.
//!
//! All but `draw` is plain Rust, with tests.

pub mod draw;
pub mod select;

/// How a stretch of text shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    Plain,
    Strong,
    /// `code`: the code font, in a small box.
    Code,
    /// A link: its target is in [`Span::link`].
    Link,
}

/// A stretch of text in one style.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    /// Where a link goes, as written, like `src/a.rs#L10`.
    pub link: Option<String>,
}

impl Span {
    fn new(text: impl Into<String>, style: Style) -> Span {
        Span {
            text: text.into(),
            style,
            link: None,
        }
    }
}

/// A block of text.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Text that wraps. `marker`, like `•` or `2.`, hangs before it, for
    /// a list's item.
    Text {
        spans: Vec<Span>,
        heading: bool,
        marker: Option<String>,
    },
    /// A fenced code block's lines, as they are.
    Code(Vec<String>),
    /// A suggested change's new lines, from a ```` ```suggestion ```` fence
    /// in a comment.
    Suggestion(Vec<String>),
    /// Room between paragraphs.
    Space,
}

/// Text as it was written, like a comment: each line its own, with
/// `code` and fenced code blocks as code.
pub fn comment_text(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut code: Option<Vec<String>> = None;
    // Which kind of fence is open: a suggestion's, or plain code.
    let mut suggested = false;
    for line in text.split('\n') {
        let fence = is_fence(line);
        match &mut code {
            Some(lines) if fence => {
                let lines = std::mem::take(lines);
                code = None;
                if suggested {
                    suggested = false;
                    blocks.push(suggestion_label());
                    blocks.push(Block::Suggestion(lines));
                } else {
                    blocks.push(Block::Code(lines));
                }
            }
            Some(lines) => lines.push(line.to_string()),
            None if fence => {
                code = Some(Vec::new());
                suggested = is_suggestion(line);
            }
            None => blocks.push(Block::Text {
                spans: code_spans(line),
                heading: false,
                marker: None,
            }),
        }
    }
    if let Some(lines) = code {
        if suggested {
            blocks.push(suggestion_label());
            blocks.push(Block::Suggestion(lines));
        } else {
            blocks.push(Block::Code(lines));
        }
    }
    blocks
}

/// The label right before a suggested change's lines.
fn suggestion_label() -> Block {
    Block::Text {
        spans: vec![Span::new("Suggested change", Style::Strong)],
        heading: false,
        marker: None,
    }
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

/// A fence that opens a suggested change: ```` ```suggestion ````.
fn is_suggestion(line: &str) -> bool {
    let t = line.trim_start();
    let info = t
        .strip_prefix("```")
        .or_else(|| t.strip_prefix("~~~"))
        .unwrap_or_default();
    info.trim() == "suggestion"
}

/// `code` on one line; everything else stays text.
pub fn code_spans(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        match after.find('`') {
            Some(end) if end > 0 => {
                if start > 0 {
                    spans.push(Span::new(&rest[..start], Style::Plain));
                }
                spans.push(Span::new(&after[..end], Style::Code));
                rest = &after[end + 1..];
            }
            _ => {
                // No closing one: the rest is text, the backtick too.
                break;
            }
        }
    }
    if !rest.is_empty() || spans.is_empty() {
        spans.push(Span::new(rest, Style::Plain));
    }
    spans
}

/// A little markdown, as kopling's own text uses it. A list item goes on
/// over the indented lines after it. No HTML is ever passed through.
pub fn markdown(text: &str) -> Vec<Block> {
    struct State {
        blocks: Vec<Block>,
        items: Vec<String>,
        ordered: bool,
        para: Vec<String>,
    }
    impl State {
        fn push(&mut self, block: Block) {
            // Room between blocks, as paragraphs' margins.
            if !self.blocks.is_empty() && self.blocks.last() != Some(&Block::Space) {
                self.blocks.push(Block::Space);
            }
            self.blocks.push(block);
        }
        fn flush(&mut self) {
            if !self.items.is_empty() {
                let ordered = self.ordered;
                for (i, item) in std::mem::take(&mut self.items).into_iter().enumerate() {
                    let marker = if ordered {
                        format!("{}.", i + 1)
                    } else {
                        "•".into()
                    };
                    let block = Block::Text {
                        spans: inline(&item),
                        heading: false,
                        marker: Some(marker),
                    };
                    // A list's items sit close together.
                    if i == 0 {
                        self.push(block);
                    } else {
                        self.blocks.push(block);
                    }
                }
            }
            if !self.para.is_empty() {
                let text = std::mem::take(&mut self.para).join(" ");
                self.push(Block::Text {
                    spans: inline(&text),
                    heading: false,
                    marker: None,
                });
            }
        }
    }
    let mut s = State {
        blocks: Vec::new(),
        items: Vec::new(),
        ordered: false,
        para: Vec::new(),
    };
    let mut code: Option<Vec<String>> = None;
    for line in text.split('\n') {
        let trimmed = line.trim();
        if let Some(lines) = &mut code {
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let lines = std::mem::take(lines);
                code = None;
                s.push(Block::Code(lines));
            } else {
                lines.push(line.to_string());
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            s.flush();
            code = Some(Vec::new());
        } else if trimmed.is_empty() {
            if !s.para.is_empty() {
                s.flush();
            }
        } else if let Some(title) = heading(trimmed) {
            s.flush();
            s.push(Block::Text {
                spans: inline(title),
                heading: true,
                marker: None,
            });
        } else if let Some((ordered, item)) = list_item(trimmed) {
            if !s.para.is_empty() || (!s.items.is_empty() && s.ordered != ordered) {
                s.flush();
            }
            s.ordered = ordered;
            s.items.push(item.to_string());
        } else if !s.items.is_empty() && line.starts_with(' ') {
            let last = s.items.last_mut().expect("items isn't empty");
            last.push(' ');
            last.push_str(trimmed);
        } else {
            if !s.items.is_empty() {
                s.flush();
            }
            s.para.push(trimmed.to_string());
        }
    }
    if let Some(lines) = code {
        s.push(Block::Code(lines));
    }
    s.flush();
    s.blocks
}

/// `# Title` to `### Title`: the title.
fn heading(line: &str) -> Option<&str> {
    let hashes = line.len() - line.trim_start_matches('#').len();
    let rest = &line[hashes..];
    ((1..=3).contains(&hashes) && rest.starts_with(' ')).then(|| &rest[1..])
}

/// `- item`, `* item`, `1. item` or `1) item`: whether it is numbered,
/// and the item.
fn list_item(line: &str) -> Option<(bool, &str)> {
    if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some((false, rest));
    }
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &line[digits..];
    if digits > 0 && (rest.starts_with(". ") || rest.starts_with(") ")) {
        return Some((true, &rest[2..]));
    }
    None
}

/// **bold**, `code` and [links](target) on one line.
pub fn inline(text: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    let flush = |plain: &mut String, spans: &mut Vec<Span>| {
        if !plain.is_empty() {
            spans.push(Span::new(std::mem::take(plain), Style::Plain));
        }
    };
    while i < text.len() {
        let rest = &text[i..];
        if let Some(inner) = rest.strip_prefix("**")
            && let Some(end) = inner.find("**")
            && end > 0
            && !inner[..end].contains('*')
        {
            flush(&mut plain, &mut spans);
            spans.push(Span::new(&inner[..end], Style::Strong));
            i += 2 + end + 2;
        } else if let Some(inner) = rest.strip_prefix('`')
            && let Some(end) = inner.find('`')
            && end > 0
        {
            flush(&mut plain, &mut spans);
            spans.push(Span::new(&inner[..end], Style::Code));
            i += 1 + end + 1;
        } else if let Some((label, target, len)) = link(rest) {
            flush(&mut plain, &mut spans);
            // A link's label may have bold or code in it: shown as its
            // text, as a link.
            let text: String = inline(label).into_iter().map(|s| s.text).collect();
            spans.push(Span {
                text,
                style: Style::Link,
                link: Some(target.to_string()),
            });
            i += len;
        } else {
            let c = rest.chars().next().expect("not at the end");
            plain.push(c);
            i += c.len_utf8();
        }
    }
    flush(&mut plain, &mut spans);
    spans
}

/// `[label](target)` at the start of `text`: its label, target, and
/// length. The target has no spaces or `)`.
fn link(text: &str) -> Option<(&str, &str, usize)> {
    let inner = text.strip_prefix('[')?;
    let close = inner.find(']')?;
    let label = &inner[..close];
    let after = inner[close + 1..].strip_prefix('(')?;
    let end = after.find(|c: char| c == ')' || c.is_whitespace())?;
    if end == 0 || !after[end..].starts_with(')') {
        return None;
    }
    Some((label, &after[..end], 1 + close + 2 + end + 1))
}

/// A laid-out line: what one row shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub kind: LineKind,
    /// Its pieces, left to right. Empty for an empty line.
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LineKind {
    /// A line of text. `marker` shows on a list item's first line; its
    /// other lines hang under the text. `hang` says it has one.
    Text {
        heading: bool,
        marker: Option<String>,
        hang: bool,
    },
    /// A line of a code block, which shows in a box: `first` and `last`
    /// say where the box starts and ends.
    Code {
        first: bool,
        last: bool,
        /// The lines of a suggested change, which show green.
        suggested: bool,
    },
    Space,
}

/// How wide text is, in pixels. The app asks the window's fonts; tests
/// count characters.
pub trait Measure {
    fn width(&self, text: &str, style: Style, heading: bool) -> f32;
    /// Room a code span takes around its text: its padding and border.
    fn code_pad(&self) -> f32;
    /// How far a list item's text hangs in from its marker.
    fn hang(&self) -> f32;
}

/// Lays `blocks` out in lines no wider than `width`. Words wrap at
/// spaces; a word wider than a line breaks anywhere. Code blocks don't
/// wrap: their lines are cut where the box ends.
pub fn wrap(blocks: &[Block], width: f32, m: &dyn Measure) -> Vec<Line> {
    let mut lines = Vec::new();
    for block in blocks {
        match block {
            Block::Space => lines.push(Line {
                kind: LineKind::Space,
                spans: Vec::new(),
            }),
            Block::Code(code) | Block::Suggestion(code) => {
                let suggested = matches!(block, Block::Suggestion(_));
                let n = code.len().max(1);
                for i in 0..n {
                    let text = code.get(i).cloned().unwrap_or_default();
                    lines.push(Line {
                        kind: LineKind::Code {
                            first: i == 0,
                            last: i + 1 == n,
                            suggested,
                        },
                        spans: vec![Span::new(text, Style::Code)],
                    });
                }
            }
            Block::Text {
                spans,
                heading,
                marker,
            } => {
                let room = if marker.is_some() {
                    width - m.hang()
                } else {
                    width
                };
                for (i, pieces) in wrap_spans(spans, room, *heading, m).into_iter().enumerate() {
                    lines.push(Line {
                        kind: LineKind::Text {
                            heading: *heading,
                            marker: if i == 0 { marker.clone() } else { None },
                            hang: marker.is_some(),
                        },
                        spans: pieces,
                    });
                }
            }
        }
    }
    lines
}

/// A word, or the spaces after it, in one style.
struct Token<'a> {
    text: &'a str,
    span: usize,
    space: bool,
}

/// One paragraph's spans in lines no wider than `width`.
fn wrap_spans(spans: &[Span], width: f32, heading: bool, m: &dyn Measure) -> Vec<Vec<Span>> {
    let mut tokens = Vec::new();
    for (i, span) in spans.iter().enumerate() {
        let mut start = 0;
        let mut space = None;
        for (at, c) in span.text.char_indices() {
            let is_space = c == ' ';
            if space != Some(is_space) {
                if at > start {
                    tokens.push(Token {
                        text: &span.text[start..at],
                        span: i,
                        space: space == Some(true),
                    });
                }
                start = at;
                space = Some(is_space);
            }
        }
        if start < span.text.len() {
            tokens.push(Token {
                text: &span.text[start..],
                span: i,
                space: space == Some(true),
            });
        }
    }
    let width_of = |t: &Token| {
        let style = spans[t.span].style;
        let mut w = m.width(t.text, style, heading);
        if style == Style::Code {
            // The box's sides, at the span's ends.
            let text = &spans[t.span].text;
            let first = std::ptr::eq(t.text.as_ptr(), text.as_ptr());
            let last = std::ptr::eq(
                t.text.as_ptr().wrapping_add(t.text.len()),
                text.as_ptr().wrapping_add(text.len()),
            );
            w += m.code_pad() / 2.0 * (f32::from(u8::from(first)) + f32::from(u8::from(last)));
        }
        w
    };

    let mut lines: Vec<Vec<(usize, String)>> = vec![Vec::new()];
    let mut used = 0.0;
    for t in &tokens {
        let w = width_of(t);
        let wrapped = lines.len() > 1;
        let line = lines.last_mut().expect("there is a line");
        if t.space {
            // Spaces at a line's start are dropped once it wrapped;
            // at its end they may hang over.
            if line.is_empty() && wrapped {
                continue;
            }
            line.push((t.span, t.text.to_string()));
            used += w;
            continue;
        }
        if used + w <= width || line.is_empty() && w <= width {
            line.push((t.span, t.text.to_string()));
            used += w;
            continue;
        }
        if w <= width {
            // The word goes on the next line, without the spaces before.
            trim_end(line);
            lines.push(vec![(t.span, t.text.to_string())]);
            used = w;
            continue;
        }
        // A word wider than a line: on a line of its own, broken where
        // it must.
        let style = spans[t.span].style;
        if !line.is_empty() {
            trim_end(line);
            lines.push(Vec::new());
            used = 0.0;
        }
        let mut piece = String::new();
        for c in t.text.chars() {
            let mut next = piece.clone();
            next.push(c);
            let fits = used + m.width(&next, style, heading) <= width;
            let line_empty = lines.last().is_some_and(Vec::is_empty);
            if !(fits || (piece.is_empty() && line_empty)) {
                let line = lines.last_mut().expect("there is a line");
                if piece.is_empty() {
                    trim_end(line);
                } else {
                    line.push((t.span, std::mem::take(&mut piece)));
                }
                lines.push(Vec::new());
                used = 0.0;
            }
            piece.push(c);
        }
        if !piece.is_empty() {
            used += m.width(&piece, style, heading);
            lines
                .last_mut()
                .expect("there is a line")
                .push((t.span, piece));
        }
    }
    lines.into_iter().map(|line| merge(line, spans)).collect()
}

fn trim_end(line: &mut Vec<(usize, String)>) {
    while line.last().is_some_and(|(_, t)| t.trim().is_empty()) {
        line.pop();
    }
}

/// A line's pieces, with the pieces of one span joined again.
fn merge(line: Vec<(usize, String)>, spans: &[Span]) -> Vec<Span> {
    let mut out: Vec<(usize, Span)> = Vec::new();
    for (i, text) in line {
        match out.last_mut() {
            Some((j, span)) if *j == i => span.text.push_str(&text),
            _ => out.push((
                i,
                Span {
                    text,
                    style: spans[i].style,
                    link: spans[i].link.clone(),
                },
            )),
        }
    }
    out.into_iter().map(|(_, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One pixel a character; code spans have 2 of room.
    struct Chars;
    impl Measure for Chars {
        fn width(&self, text: &str, _: Style, _: bool) -> f32 {
            text.chars().count() as f32
        }
        fn code_pad(&self) -> f32 {
            2.0
        }
        fn hang(&self) -> f32 {
            2.0
        }
    }

    fn texts(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.text.as_str()).collect())
            .collect()
    }

    fn plain(text: &str) -> Span {
        Span::new(text, Style::Plain)
    }

    fn code(text: &str) -> Span {
        Span::new(text, Style::Code)
    }

    #[test]
    fn comment_text_keeps_lines_and_finds_code() {
        let blocks = comment_text("Why `x`?\nSee:\n```\nlet a = 1;\n  b\n```\nok");
        assert_eq!(
            blocks,
            [
                Block::Text {
                    spans: vec![plain("Why "), code("x"), plain("?")],
                    heading: false,
                    marker: None
                },
                Block::Text {
                    spans: vec![plain("See:")],
                    heading: false,
                    marker: None
                },
                Block::Code(vec!["let a = 1;".into(), "  b".into()]),
                Block::Text {
                    spans: vec![plain("ok")],
                    heading: false,
                    marker: None
                },
            ]
        );
    }

    #[test]
    fn a_code_block_without_its_end_runs_to_the_end() {
        assert_eq!(comment_text("```\na"), [Block::Code(vec!["a".into()])]);
    }

    #[test]
    fn a_lone_backtick_stays_text() {
        assert_eq!(code_spans("a ` b"), [plain("a ` b")]);
        assert_eq!(code_spans("``"), [plain("``")]);
        assert_eq!(code_spans(""), [plain("")]);
    }

    #[test]
    fn markdown_has_headings_lists_and_paragraphs() {
        let blocks = markdown(
            "# Title\n\nOne\ntwo **bold**\n\n- a\n  more\n- b\n\n1. x\n2) y\n```\ncode\n```",
        );
        let text =
            |spans: &Vec<Span>| -> String { spans.iter().map(|s| s.text.as_str()).collect() };
        let shown: Vec<String> = blocks
            .iter()
            .map(|b| match b {
                Block::Text {
                    spans,
                    heading: true,
                    ..
                } => format!("# {}", text(spans)),
                Block::Text {
                    spans,
                    marker: Some(m),
                    ..
                } => format!("{m} {}", text(spans)),
                Block::Text { spans, .. } => text(spans),
                Block::Code(lines) => format!("```{}", lines.join("|")),
                Block::Suggestion(lines) => format!("```suggestion{}", lines.join("|")),
                Block::Space => "".into(),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "# Title",
                "",
                "One two bold",
                "",
                "• a more",
                "• b",
                "",
                "1. x",
                "2. y",
                "",
                "```code"
            ]
        );
    }

    #[test]
    fn inline_finds_bold_code_and_links() {
        let spans = inline("A **b** `c` [the `d`](src/a.rs#L2) [no](x y) end");
        assert_eq!(spans[0], plain("A "));
        assert_eq!(spans[1], Span::new("b", Style::Strong));
        assert_eq!(spans[3], code("c"));
        assert_eq!(
            spans[5],
            Span {
                text: "the d".into(),
                style: Style::Link,
                link: Some("src/a.rs#L2".into())
            }
        );
        assert_eq!(spans[6], plain(" [no](x y) end"));
    }

    #[test]
    fn wraps_at_spaces() {
        let blocks = comment_text("one two three four");
        assert_eq!(
            texts(&wrap(&blocks, 9.0, &Chars)),
            ["one two", "three", "four"]
        );
    }

    #[test]
    fn breaks_a_word_wider_than_the_line() {
        let blocks = comment_text("ab abcdefghij");
        assert_eq!(
            texts(&wrap(&blocks, 4.0, &Chars)),
            ["ab", "abcd", "efgh", "ij"]
        );
    }

    #[test]
    fn code_spans_take_their_box_and_keep_their_style() {
        // `abc` is 3 letters and 2 of box: 5 in all.
        let lines = wrap(&comment_text("x `abc` y"), 7.0, &Chars);
        assert_eq!(texts(&lines), ["x abc", "y"]);
        assert_eq!(lines[0].spans[1], code("abc"));
    }

    #[test]
    fn an_empty_line_stays_a_line() {
        let lines = wrap(&comment_text("a\n\nb"), 10.0, &Chars);
        assert_eq!(texts(&lines), ["a", "", "b"]);
    }

    #[test]
    fn a_list_item_hangs_under_its_marker() {
        let lines = wrap(&markdown("- one two"), 5.0, &Chars);
        assert_eq!(texts(&lines), ["one", "two"]);
        assert_eq!(
            lines[0].kind,
            LineKind::Text {
                heading: false,
                marker: Some("•".into()),
                hang: true
            }
        );
        assert_eq!(
            lines[1].kind,
            LineKind::Text {
                heading: false,
                marker: None,
                hang: true
            }
        );
    }

    #[test]
    fn code_blocks_keep_their_lines() {
        let lines = wrap(
            &comment_text("```\na long line of code\nb\n```"),
            4.0,
            &Chars,
        );
        assert_eq!(texts(&lines), ["a long line of code", "b"]);
        assert_eq!(
            lines[0].kind,
            LineKind::Code {
                first: true,
                last: false,
                suggested: false
            }
        );
    }

    #[test]
    fn a_suggestion_shows_under_its_label() {
        assert_eq!(
            comment_text("Try:\n```suggestion\nlet a = 2;\n```"),
            [
                Block::Text {
                    spans: vec![plain("Try:")],
                    heading: false,
                    marker: None
                },
                Block::Text {
                    spans: vec![Span::new("Suggested change", Style::Strong)],
                    heading: false,
                    marker: None
                },
                Block::Suggestion(vec!["let a = 2;".into()]),
            ]
        );
    }

    #[test]
    fn a_suggestion_without_its_end_shows_its_label() {
        assert_eq!(
            comment_text("```suggestion \nx"),
            [
                Block::Text {
                    spans: vec![Span::new("Suggested change", Style::Strong)],
                    heading: false,
                    marker: None
                },
                Block::Suggestion(vec!["x".into()]),
            ]
        );
    }

    #[test]
    fn a_fence_that_is_not_a_suggestion_is_code() {
        assert_eq!(
            comment_text("```rust\nx\n```"),
            [Block::Code(vec!["x".into()])]
        );
    }

    #[test]
    fn a_suggestion_wraps_like_code() {
        let lines = wrap(&comment_text("Try:\n```suggestion\nx\n```"), 20.0, &Chars);
        assert_eq!(texts(&lines), ["Try:", "Suggested change", "x"]);
        assert_eq!(
            lines[2].kind,
            LineKind::Code {
                first: true,
                last: true,
                suggested: true
            }
        );
    }
}
