//! Frame times, for the spike's speed check. With `KOPLING_FRAMES=1`, it
//! prints every 2 seconds of drawing: how many frames, the slowest gap
//! between two frames, how many took over 16 ms, and the slowest render.
//! `KOPLING_BENCH` turns it on too, and adds a total at the end.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

pub struct Frames {
    on: bool,
    last: Cell<Option<Instant>>,
    since: Cell<Option<Instant>>,
    stats: RefCell<Stats>,
    total: RefCell<Stats>,
}

#[derive(Default)]
struct Stats {
    frames: u32,
    slow: u32,
    worst_gap: Duration,
    worst_render: Duration,
}

/// Gaps longer than this are idle time, not a slow frame.
const IDLE: Duration = Duration::from_millis(100);
const FRAME: Duration = Duration::from_millis(16);

impl Default for Frames {
    fn default() -> Frames {
        Frames::new()
    }
}

impl Frames {
    pub fn new() -> Frames {
        Frames {
            on: std::env::var_os("KOPLING_FRAMES").is_some()
                || std::env::var_os("KOPLING_BENCH").is_some(),
            last: Cell::new(None),
            since: Cell::new(None),
            stats: RefCell::new(Stats::default()),
            total: RefCell::new(Stats::default()),
        }
    }

    /// The canvas's render took `took`.
    pub fn rendered(&self, took: Duration) {
        if self.on {
            for s in [&self.stats, &self.total] {
                let mut s = s.borrow_mut();
                s.worst_render = s.worst_render.max(took);
            }
        }
    }

    /// A frame was painted.
    pub fn painted(&self) {
        if !self.on {
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.last.get() {
            let gap = now - last;
            if gap < IDLE {
                for s in [&self.stats, &self.total] {
                    let mut s = s.borrow_mut();
                    s.frames += 1;
                    s.worst_gap = s.worst_gap.max(gap);
                    if gap > FRAME + Duration::from_millis(1) {
                        s.slow += 1;
                    }
                }
            }
        }
        let mut s = self.stats.borrow_mut();
        self.last.set(Some(now));
        let since = *self.since.get().get_or_insert(now);
        self.since.set(Some(since));
        if now - since >= Duration::from_secs(2) {
            if s.frames > 0 {
                eprintln!(
                    "frames: {} in 2 s, {} over 16 ms, slowest gap {:.1} ms, slowest render {:.1} ms",
                    s.frames,
                    s.slow,
                    s.worst_gap.as_secs_f64() * 1000.0,
                    s.worst_render.as_secs_f64() * 1000.0
                );
            }
            *s = Stats::default();
            self.since.set(Some(now));
        }
    }

    /// Prints the frames since the start, and clears them.
    pub fn total(&self, label: &str) {
        let s = std::mem::take(&mut *self.total.borrow_mut());
        eprintln!(
            "{label}: {} frames, {} over 16 ms, slowest gap {:.1} ms, slowest render {:.1} ms",
            s.frames,
            s.slow,
            s.worst_gap.as_secs_f64() * 1000.0,
            s.worst_render.as_secs_f64() * 1000.0
        );
    }
}
