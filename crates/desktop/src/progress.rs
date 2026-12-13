//! Waiting on slow work: a card with a moving bar and a clock, for an
//! agent or a clone, and a slim bar along the top of the canvas while
//! the changes load.
//!
//! The bar moves with GPUI's `with_animation`, which asks for the next
//! frame: the view that draws it draws again each frame while it shows,
//! and its clock with it.

use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::repo::model::Model;
use crate::theme::Palette;

/// The top bar shows only once a load takes longer than this, so quick
/// reloads don't flash it.
pub const TOP_DELAY: Duration = Duration::from_millis(300);

/// One slide of the moving part.
const SLIDE: Duration = Duration::from_millis(1400);

/// The moving part's width, as a share of the bar.
const PART: f32 = 0.35;

/// "0:07", "1:42".
pub fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Where the moving part's left edge is, as a share of the bar's width,
/// `t` of the way through a slide: from just off the left edge
/// (`translateX(-100%)`) to just off the right (`translateX(290%)`).
pub fn slide_left(t: f32) -> f32 {
    PART * (-1.0 + 3.9 * t)
}

/// "Cloning **owner/name**…": `before`, then `strong` in bold, then
/// `after`, as one text that wraps.
pub fn words(before: &str, strong: &str, after: &str) -> StyledText {
    let text = format!("{before}{strong}{after}");
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    StyledText::new(text).with_highlights([(before.len()..before.len() + strong.len(), bold)])
}

/// The tab's loads, in `Model::progress`.
#[derive(Default)]
pub struct State {
    /// When the load that runs started, if it shows the bar: a live
    /// update or a step is quiet.
    since: Option<Instant>,
}

impl Model {
    /// Called as a load starts: a load that isn't `quiet` shows the bar
    /// along the top of the canvas while it runs.
    pub(crate) fn load_started(&mut self, quiet: bool) {
        self.progress.since = (!quiet).then(Instant::now);
    }
}

/// The moving bar alone, `height` tall, in a track of `track`. `round`
/// gives it round ends, as the card's.
pub fn bar(id: impl Into<ElementId>, height: f32, round: bool, track: Hsla, pal: Palette) -> Div {
    let accent = pal.accent;
    div()
        .relative()
        .w_full()
        .h(px(height))
        .flex_none()
        .overflow_hidden()
        .bg(track)
        .when(round, |el| el.rounded_full())
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(PART))
                .bg(accent)
                .when(round, |el| el.rounded_full())
                .with_animation(
                    id,
                    Animation::new(SLIDE).repeat().with_easing(ease_in_out),
                    |el, t| el.left(relative(slide_left(t))),
                ),
        )
}

/// What is happening (`head`), a moving bar, and how long so far since
/// `started`.
pub fn card(
    id: impl Into<ElementId>,
    head: impl IntoElement,
    started: Instant,
    pal: Palette,
) -> Div {
    let seconds = started.elapsed().as_secs();
    div()
        .px(px(12.0))
        .py(px(10.0))
        .border_1()
        .border_color(pal.border.blend(pal.accent.opacity(0.4)))
        .rounded(px(6.0))
        .bg(pal.surface.blend(pal.accent.opacity(0.06)))
        .text_size(px(13.0))
        .text_color(pal.text)
        .child(
            div()
                .flex()
                .justify_between()
                .items_baseline()
                .gap(px(8.0))
                .child(div().min_w_0().child(head))
                .child(
                    div()
                        .flex_none()
                        .text_color(pal.muted)
                        .child(clock(seconds)),
                ),
        )
        .child(
            div()
                .mt(px(8.0))
                .child(bar(id, 4.0, true, pal.accent.opacity(0.18), pal)),
        )
}

/// The slim bar along the top of the canvas, while the changes load
/// and it took longer than [`TOP_DELAY`]. One line in `Tab::render`, in
/// the canvas's box. It asks for frames while the load runs, to show
/// once the delay is past.
pub fn top_bar(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    if !m.is_loading() {
        return None;
    }
    let since = m.progress.since?;
    let shown = since.elapsed() >= TOP_DELAY;
    Some(
        crate::widgets::spot(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .when(!shown, |el| el.opacity(0.0))
                .child(bar(
                    "top-progress",
                    3.0,
                    false,
                    pal.accent.opacity(0.12),
                    pal,
                )),
            "top-progress",
        )
        .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::{clock, slide_left};

    #[test]
    fn the_clock_shows_minutes_and_seconds() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(7), "0:07");
        assert_eq!(clock(102), "1:42");
        assert_eq!(clock(3600), "60:00");
    }

    #[test]
    fn the_moving_part_crosses_the_whole_bar() {
        assert!((slide_left(0.0) + 0.35).abs() < 1e-6);
        assert!(slide_left(1.0) > 1.0);
    }
}
