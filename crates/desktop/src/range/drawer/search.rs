//! The drawer's search box: typing, running a search, and loading more
//! commits.

use super::*;

impl Drawer {
    /// The search box, made the first time the commits show.
    pub(super) fn search_box(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(search) = &self.search {
            return search.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search commits"));
        let sub = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, input, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    let text = input.read(cx).value().to_string();
                    this.typed(text, cx);
                }
                InputEvent::PressEnter { shift, .. } => this.pick_first(*shift, window, cx),
                // Typing before the graph shows: the keys stay here.
                InputEvent::Focus => this.placed = true,
                InputEvent::Blur => {}
            },
        );
        self._subscriptions.push(sub);
        self.search = Some(input.clone());
        input
    }

    /// The search box changed: search once typing pauses. An empty box
    /// ends the search at once.
    pub(super) fn typed(&mut self, text: String, cx: &mut Context<Self>) {
        let words = text.trim().to_string();
        if words.is_empty() {
            self.end_search(cx);
            return;
        }
        self.wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_WAIT).await;
            let _ = this.update(cx, |this, cx| {
                this.wait = None;
                if this.asked != words {
                    this.asked = words;
                    this.found_limit = PAGE;
                    this.cursor = None;
                    this.hover = None;
                    this.found_scroll = UniformListScrollHandle::new();
                }
                this.run_search(cx);
            });
        }));
    }

    /// Reads the matches, in the background. Does nothing with no search.
    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        if !self.is_searching() {
            return;
        }
        let (server, repo, query) = (self.server.clone(), self.repo.clone(), self.asked.clone());
        let (limit, remotes) = (self.found_limit, self.remotes);
        let work = cx.background_spawn(async move {
            api::history::search(&server, &repo, &query, limit, remotes).map(|mut h| {
                // No uncommitted row among the matches.
                h.head = None;
                Arc::new(Graph::new(h))
            })
        });
        self.searching = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.searching = None;
                match result {
                    Ok(found) => {
                        this.found = Some(found);
                        this.search_error = None;
                    }
                    Err(e) => this.search_error = Some(format!("{e:#}")),
                }
                this.remerge();
                cx.notify();
            });
        }));
    }

    /// Back to the graph, where it was.
    pub(super) fn end_search(&mut self, cx: &mut Context<Self>) {
        self.wait = None;
        self.searching = None;
        if self.is_searching() {
            self.cursor = None;
        }
        self.asked.clear();
        self.found = None;
        self.search_error = None;
        self.hover = None;
        self.remerge();
        cx.notify();
    }

    /// Empties the search box. False when it was empty.
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = self.search.clone() else {
            return false;
        };
        if search.read(cx).value().is_empty() {
            return false;
        }
        search.update(cx, |s, cx| s.set_value("", window, cx));
        self.end_search(cx);
        true
    }

    pub(super) fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.is_searching() {
            self.found_limit += PAGE;
            self.run_search(cx);
        } else {
            self.limit += PAGE;
            self.load(cx);
        }
    }

    /// Whether the Commits tab shows, where the keys below work.
    pub fn on_commits(&self) -> bool {
        self.page == Page::Commits
    }

    /// Whether the search box has the keys.
    pub fn search_focused(&self, window: &Window, cx: &App) -> bool {
        self.search
            .as_ref()
            .is_some_and(|s| s.focus_handle(cx).is_focused(window))
    }

    /// Puts the keys in the search box, its words selected.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.search_box(window, cx);
        search.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }
}
