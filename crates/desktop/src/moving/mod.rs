//! Moving boxes: with **Lock boxes** off, a drag on a card or a box moves
//! it, and a box takes what it holds along. A card in a box stays inside
//! it. The lines of what moved find a new way once it is dropped. A new
//! layout with the same cards and links keeps them where they were moved;
//! any other one starts over. The lock is in the saved view, on by
//! default. Where things were moved is not saved.
//!
//! The canvas does the drag (`CanvasView::on_down`); `logic` says what
//! moves and draws the new lines.

pub mod logic;

use std::sync::Arc;

use gpui_kit::*;

use crate::api::view::{self, SavedView};
use crate::repo::model::Model;
use crate::saved_view::{Saved, saved};
use crate::world::World;

use logic::Offsets;

actions!(kopling, [ToggleLock]);

pub struct State {
    /// The boxes stay in place: a drag pans the canvas instead.
    pub locked: bool,
    /// How far each node was moved by hand, by id.
    offsets: Offsets,
    /// The shape of the last layout: see `logic::shape`.
    shape: Option<u64>,
    /// A drop's new lines, worked out off the main thread.
    dropping: Option<Task<()>>,
    /// The next layout keeps moved cards where they are, even with other
    /// cards or links: it shows the checked graph of the same load.
    carry: bool,
}

impl State {
    /// Locked unless the saved view says otherwise.
    pub fn new(cx: &App) -> State {
        State {
            locked: saved(cx).locked.unwrap_or(true),
            offsets: Offsets::new(),
            shape: None,
            dropping: None,
            carry: false,
        }
    }

    /// The next layout shows the checked graph after the quick one, the
    /// same load: what was moved stays where it is.
    pub fn carry(&mut self) {
        self.carry = true;
    }

    /// What a new layout needs to keep moved cards where they are in
    /// `world`, the one that shows.
    pub fn keep(&self, world: Option<&World>) -> Keep {
        let at = match world {
            Some(w) if self.carry && !self.offsets.is_empty() => w
                .nodes
                .iter()
                .filter(|n| self.offsets.contains_key(&n.id))
                .map(|n| (n.id.clone(), (n.at.x, n.at.y)))
                .collect(),
            _ => Default::default(),
        };
        Keep {
            shape: self.shape,
            offsets: self.offsets.clone(),
            at,
        }
    }

    /// A new layout of this shape came, with what it kept moved.
    pub fn laid(&mut self, (shape, offsets): (u64, Offsets)) {
        self.offsets = offsets;
        self.shape = Some(shape);
        self.dropping = None;
        self.carry = false;
    }
}

/// The moves a layout keeps.
pub struct Keep {
    shape: Option<u64>,
    offsets: Offsets,
    /// Where each moved node is now, when they stay put whatever the new
    /// layout is: see [`State::carry`].
    at: std::collections::HashMap<String, (f32, f32)>,
}

/// Off the main thread, after a layout: the world with the moved cards
/// kept where they were, if it has the same cards and links, or if the
/// moves carry over. And its shape and the moves it kept, for
/// [`State::laid`].
pub fn kept(world: World, keep: Keep) -> (World, (u64, Offsets)) {
    let shape = logic::shape(&world);
    let offsets = if !keep.at.is_empty() {
        logic::offsets_to(&world, &keep.at)
    } else if keep.shape == Some(shape) {
        keep.offsets
    } else {
        Offsets::new()
    };
    (logic::with_offsets(world, &offsets), (shape, offsets))
}

impl Model {
    /// Locks the boxes in place, or lets them move. Saved for every tab.
    pub fn toggle_lock(&mut self, cx: &mut Context<Self>) {
        let locked = !self.moving.locked;
        self.moving.locked = locked;
        cx.default_global::<Saved>().0.locked = Some(locked);
        let change = SavedView {
            locked: Some(locked),
            ..SavedView::default()
        };
        let server = self.server.clone();
        cx.background_spawn(async move {
            if let Err(e) = view::save(&server, &change, &[]) {
                kopling_log::warn!("couldn't save the lock: {e:#}");
            }
        })
        .detach();
        cx.notify();
    }

    /// The menu's row: "Lock boxes: on", and its note.
    pub fn lock_label(&self) -> (&'static str, &'static str) {
        if self.moving.locked {
            (
                "Lock boxes: on",
                "Boxes are locked in place. Unlock them to move them.",
            )
        } else {
            ("Lock boxes: off", "Boxes can be moved. Lock them in place.")
        }
    }

    /// Node `i` of `from` and all it holds were dropped `delta` away. The
    /// new world comes once the lines that moved found their way; the
    /// canvas shows the drop until then.
    pub fn drop_moved(
        &mut self,
        from: Arc<World>,
        ids: Vec<usize>,
        delta: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        for &i in &ids {
            let offset = self
                .moving
                .offsets
                .entry(from.nodes[i].id.clone())
                .or_default();
            offset.0 += delta.0;
            offset.1 += delta.1;
        }
        let base = from.clone();
        let work = cx.background_spawn(async move { logic::moved(&base, &ids, delta) });
        self.moving.dropping = Some(cx.spawn(async move |this, cx| {
            let world = work.await;
            let _ = this.update(cx, |this, cx| {
                this.moving.dropping = None;
                // A new layout came meanwhile: it has the move already.
                if this.world.as_ref().is_some_and(|w| Arc::ptr_eq(w, &from)) {
                    this.world = Some(Arc::new(world));
                    cx.notify();
                }
            });
        }));
    }
}

/// The lock's action, for the menu's row.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(crate::keys::on(model, |m, _: &ToggleLock, _, cx| {
        m.toggle_lock(cx)
    }))
}
