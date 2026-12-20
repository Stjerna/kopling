//! The Comments panel, on **C**: every thread in the tab's repo, open
//! ones first. A click opens the thread's file at its line. Resolved
//! ones show on demand.

use std::collections::HashSet;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data::{CommentSide, Scope};
use super::place::Listed;
use super::time;
use crate::diff::DiffPanel;
use crate::diff::data::Side;
use crate::diff::links::{file_name, folder_hints};
use crate::repo::model::Model;
use crate::text;
use crate::theme::Palette;
use crate::widgets::{panel_header, spot};

pub struct CommentsPanel {
    model: Entity<Model>,
    diff: WeakEntity<DiffPanel>,
    show_resolved: bool,
    _model: Subscription,
}

impl CommentsPanel {
    pub fn new(model: Entity<Model>, diff: WeakEntity<DiffPanel>, cx: &mut Context<Self>) -> Self {
        model.update(cx, |m, cx| m.start_comments(cx));
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        CommentsPanel {
            model,
            diff,
            show_resolved: false,
            _model: observe,
        }
    }

    /// Opens the thread's file at its line.
    fn open(&mut self, path: String, line: u32, side: CommentSide, cx: &mut Context<Self>) {
        let side = match side {
            CommentSide::Old => Side::Old,
            CommentSide::New => Side::New,
        };
        // Comments are off while stepping: show the whole range.
        // Its line once the file shows there.
        if self.model.read(cx).stepping() {
            let jump = crate::diff::links::Jump {
                path: path.clone(),
                lines: vec![line],
                side: Some(side),
            };
            let _ = self.diff.update(cx, |d, cx| d.open_when_shown(jump, cx));
            self.model.update(cx, |m, cx| m.leave_step_for(path, cx));
            return;
        }
        let _ = self
            .diff
            .update(cx, |d, cx| d.open_at(path, line, side, cx));
    }

    #[allow(clippy::too_many_arguments)]
    fn item(
        &self,
        i: usize,
        t: &Listed,
        hints: &std::collections::HashMap<String, String>,
        selected: Option<&str>,
        several: bool,
        look: &text::draw::Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = look.pal;
        let thread = &t.thread;
        let root = thread.root();
        let answers = thread.comments.len() - 1;
        let last = thread.comments.last().unwrap_or(root);
        let hint = hints.get(&root.path).cloned().unwrap_or_default();
        let where_ = div()
            .flex()
            .min_w_0()
            .font_family(look.mono.clone())
            .text_size(px(13.0))
            .child(div().text_color(pal.muted).child(hint))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(file_name(&root.path).to_string()),
            )
            .child(div().text_color(pal.muted).child(format!(":{}", root.line)));
        let file = match &t.canvas_path {
            // On the whole change: it lives under the summary.
            _ if root.scope == Scope::Change => {
                let model = self.model.clone();
                spot(
                    div()
                        .id(("comment-thread", i))
                        .flex()
                        .px_1()
                        .mx(px(-4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|el| el.bg(pal.surface_2))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.accent)
                        .child("The whole change")
                        .on_click(move |_, _, cx| {
                            model.update(cx, |m, cx| {
                                if !m.summary.open {
                                    m.toggle_summary(cx);
                                }
                            })
                        }),
                    format!("thread:{i}"),
                )
                .into_any_element()
            }
            Some(path) => {
                let (path, line, side) = (path.clone(), root.line, root.side);
                let current = selected == Some(path.as_str());
                spot(
                    div()
                        .id(("comment-thread", i))
                        .flex()
                        .px_1()
                        .mx(px(-4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .when(current, |el| el.bg(pal.accent.opacity(0.14)))
                        .hover(|el| el.bg(pal.surface_2))
                        .child(where_.text_color(pal.accent))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open(path.clone(), line, side, cx)
                        })),
                    format!("thread:{i}"),
                )
                .into_any_element()
            }
            None => div().opacity(0.6).child(where_).into_any_element(),
        };
        let mut meta = vec![if root.author.is_empty() {
            "someone".to_string()
        } else {
            root.author.clone()
        }];
        if answers > 0 {
            meta.push(match answers {
                1 => "1 answer".into(),
                n => format!("{n} answers"),
            });
        }
        if let Some(at) = time::parse(&last.created_at) {
            meta.push(time::ago(at, time::now()));
        }
        if thread.resolved {
            meta.push("Resolved".into());
        }
        if !t.on_range
            && let Some(range) = &thread.range
        {
            meta.push(range.clone());
        }
        let place = several.then(|| {
            let label = format!("on {}", thread.place);
            if root.url.is_empty() {
                return div().child(label).into_any_element();
            }
            let url = root.url.clone();
            spot(
                div()
                    .id(("thread-place", i))
                    .text_color(pal.accent)
                    .cursor_pointer()
                    .hover(|el| el.underline())
                    .child(format!("{label} ↗"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
                format!("thread-place:{i}"),
            )
            .into_any_element()
        });
        let base = window.text_style().font();
        let body = text::draw::flowing(
            ("comment-body", i),
            &text::comment_text(&root.body),
            &base,
            look,
        )
        .order(text::select::order(text::select::Place::Comments, i as u64));
        let menu = self.thread_menu(t, cx);
        div()
            .id(("comment-item", i))
            .px_3()
            .py_2()
            .when(i > 0, |el| el.border_t_1().border_color(pal.border))
            .when(thread.resolved, |el| el.opacity(0.7))
            .child(file)
            .child(div().my_1().text_size(px(14.0)).line_clamp(3).child(body))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(10.0))
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .children(meta)
                    .children(place),
            )
            .context_menu(menu)
            .into_any_element()
    }

    /// The right-click menu of a thread: go to its line, open it in the
    /// editor, copy its text or its place, open it on GitHub.
    fn thread_menu(
        &self,
        t: &Listed,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let root = t.thread.root().clone();
        let whole = root.scope == Scope::Change;
        let path = t.canvas_path.clone();
        let this = cx.entity().downgrade();
        let model = self.model.clone();
        move |menu, _, _| {
            let mut menu = menu;
            if whole {
                menu = menu.item(crate::right_click::act(
                    "Open the summary",
                    &model,
                    |m, cx| {
                        if !m.summary.open {
                            m.toggle_summary(cx);
                        }
                    },
                ));
            } else if let Some(path) = path.clone() {
                let (go, line, side) = (this.clone(), root.line, root.side);
                let at = path.clone();
                menu = menu
                    .item(PopupMenuItem::new("Go to line").on_click(move |_, _, cx| {
                        let _ = go.update(cx, |p, cx| p.open(at.clone(), line, side, cx));
                    }))
                    .item(crate::right_click::act(
                        "Open in editor",
                        &model,
                        move |m, cx| m.open_in_editor(path.clone(), line, cx),
                    ));
            }
            if !menu.is_empty() {
                menu = menu.separator();
            }
            menu = menu.item(crate::right_click::copy("Copy text", root.body.clone()));
            if !whole {
                menu = menu.item(crate::right_click::copy(
                    "Copy path and line",
                    format!("{}:{}", root.path, root.line),
                ));
            }
            match root.url.is_empty() {
                true => menu,
                false => menu.link(format!("Open on {}", root.place.name()), root.url.clone()),
            }
        }
    }
}

impl Render for CommentsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let m = self.model.read(cx);
        let threads = m.listed_threads();
        let selected = m.selected.clone();
        let resolved = threads.iter().filter(|t| t.thread.resolved).count();
        // Say where each lives only when there is more than one place.
        let several = threads
            .iter()
            .map(|t| t.thread.place)
            .collect::<HashSet<_>>()
            .len()
            > 1;
        let shown: Vec<&Listed> = threads
            .iter()
            .filter(|t| self.show_resolved || !t.thread.resolved)
            .collect();
        let paths: Vec<&str> = shown
            .iter()
            .map(|t| t.thread.root().path.as_str())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let hints = folder_hints(&paths);
        let look = text::draw::Look {
            pal,
            mono: cx.theme().mono_font_family.clone(),
            size: px(14.0),
            on_link: None,
        };
        let model = self.model.clone();
        let header = panel_header(
            "close-comments",
            "Comments",
            pal,
            Box::new(move |_, cx| model.update(cx, |m, cx| m.toggle_comments(cx))),
        );
        let toggle = (resolved > 0).then(|| {
            spot(
                div()
                    .id("show-resolved")
                    .px_4()
                    .pb_1()
                    .text_size(px(13.0))
                    .text_color(pal.accent)
                    .cursor_pointer()
                    .hover(|el| el.underline())
                    .child(if self.show_resolved {
                        "Hide resolved".to_string()
                    } else {
                        format!("Show {resolved} resolved")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_resolved = !this.show_resolved;
                        cx.notify();
                    })),
                "show-resolved",
            )
        });
        let body = if shown.is_empty() {
            div()
                .px_4()
                .py_2()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .child(if threads.is_empty() {
                    "No comments"
                } else {
                    "Every thread is resolved."
                })
        } else {
            let items: Vec<AnyElement> = shown
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    self.item(
                        i,
                        t,
                        &hints,
                        selected.as_deref(),
                        several,
                        &look,
                        window,
                        cx,
                    )
                })
                .collect();
            div().children(items)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(pal.surface)
            .text_color(pal.text)
            .child(header)
            .children(toggle)
            .child(
                div()
                    .id("comments-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }
}
